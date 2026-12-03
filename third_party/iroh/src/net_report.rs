//! Checks the network conditions from the current host.
//!
//! NetReport is responsible for finding out the network conditions of the current host, like
//! whether it is connected to the internet via IPv4 and/or IPv6, what the NAT situation is
//! etc and reachability to the configured relays.
// Based on <https://github.com/tailscale/tailscale/blob/main/net/netcheck/netcheck.go>

#![cfg_attr(wasm_browser, allow(unused))]

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Debug,
    net::SocketAddr,
    sync::Arc,
};

use defaults::timeouts::PROBES_TIMEOUT;
use iroh_base::RelayUrl;
#[cfg(not(wasm_browser))]
use iroh_dns::dns::DnsResolver;
#[cfg(not(wasm_browser))]
use iroh_relay::{RelayConfig, quic::QuicClient};
use iroh_relay::{
    RelayMap,
    quic::{QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON},
};
use n0_error::e;
#[cfg(not(wasm_browser))]
use n0_error::stack_error;
#[cfg(not(wasm_browser))]
use n0_future::task;
use n0_future::{
    StreamExt,
    task::AbortOnDropHandle,
    time::{self, Duration, Instant},
};
use n0_watcher::{Watchable, Watcher};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{debug, trace, warn};

use self::reportgen::{ProbeFinished, ProbeReport};
#[cfg(not(wasm_browser))]
use self::reportgen::{QadProbeReport, SocketState};
#[cfg_attr(not(feature = "unstable-net-report"), allow(unreachable_pub))]
pub use self::{
    // exported primarily for use in documentation
    defaults::timeouts::TIMEOUT,
    metrics::Metrics,
    probes::Probe,
    report::{RelayLatencies, Report},
};
pub(crate) use self::{
    options::Options,
    reportgen::{IfStateDetails, QuicConfig},
};

mod defaults;
mod metrics;
mod options;
mod probes;
mod report;
mod reportgen;

#[cfg(not(wasm_browser))]
#[allow(missing_docs)]
#[stack_error(derive, add_meta)]
#[non_exhaustive]
enum QadProbeError {
    #[error("Failed to resolve relay address")]
    GetRelayAddr {
        source: self::reportgen::GetRelayAddrError,
    },
    #[error("Missing host in relay URL")]
    MissingHost,
    #[error("QUIC connection failed")]
    Quic { source: iroh_relay::quic::Error },
    #[error("Receiver dropped")]
    ReceiverDropped,
}

/// Configuration for the net report component.
///
/// Controls which probes and checks are performed when generating network reports.
/// All options default to `true`.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct NetReportConfig {
    /// Run HTTPS latency probes against relay servers.
    ///
    /// HTTPS latency probes perform an empty HTTPS GET request to each configured
    /// relay server and measure latency.
    ///
    /// They are performed in addition to the QUIC address discovery (QAD) probes.
    /// In networks that do not allow QUIC traffic, they are the only way to detect
    /// relay latencies and thus the preferred relay.
    ///
    /// Disabling them is harmless on networks that do allow QUIC traffic, but will
    /// completely prevent finding the home relay on networks that do block QUIC.
    pub https_probes: bool,

    /// Check for captive portals when generating the first report.
    ///
    /// This is done by accessing a well-known URL that is available on each relay
    /// server, `/generate_204`. If a GET request to this URL returns anything else
    /// but a 204 No Content response, we assume we are behind a captive portal.
    ///
    /// When we have detected that we are behind a captive portal, we try to contact
    /// the relay servers more frequently in case the captive portal status changes.
    pub captive_portal_check: bool,
}

impl NetReportConfig {
    /// Creates a minimal configuration that disables all optional probes and checks.
    pub fn minimal() -> Self {
        Self {
            https_probes: false,
            captive_portal_check: false,
        }
    }
}

impl Default for NetReportConfig {
    fn default() -> Self {
        Self {
            https_probes: true,
            captive_portal_check: true,
        }
    }
}

const FULL_REPORT_INTERVAL: Duration = Duration::from_secs(5 * 60);
const ENOUGH_ENDPOINTS: usize = 3;

/// Client to run net_reports.
#[derive(Debug)]
pub(crate) struct Client {
    #[cfg(not(wasm_browser))]
    socket_state: SocketState,
    metrics: Arc<Metrics>,
    probes: BTreeSet<Probe>,
    relay_map: RelayMap,
    #[cfg(not(wasm_browser))]
    qad_conns: QadConns,
    #[cfg(not(wasm_browser))]
    tls_config: rustls::ClientConfig,
    /// Whether to check for captive portals.
    captive_portal_check: bool,
    /// A collection of previously generated reports.
    ///
    /// Sometimes it is useful to look at past reports to decide what to do.
    reports: Reports,
}

#[cfg(not(wasm_browser))]
#[derive(Debug, Default)]
struct QadConns {
    v4: Option<(RelayUrl, QadConn)>,
    v6: Option<(RelayUrl, QadConn)>,
}

#[cfg(not(wasm_browser))]
impl QadConns {
    fn clear(&mut self) {
        if let Some((_, conn)) = self.v4.take() {
            conn.conn
                .close(QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON);
        }
        if let Some((_, conn)) = self.v6.take() {
            conn.conn
                .close(QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON);
        }
    }

    fn current_v4(&self) -> Option<ProbeReport> {
        if let Some((_, ref conn)) = self.v4
            && let Some(mut r) = conn.observer.get()
        {
            // grab latest rtt

            use noq_proto::PathId;
            if let Some(latency) = conn.conn.rtt(PathId::ZERO) {
                r.latency = latency;
            }
            return Some(ProbeReport::QadIpv4(r));
        }
        None
    }

    fn current_v6(&self) -> Option<ProbeReport> {
        if let Some((_, ref conn)) = self.v6
            && let Some(mut r) = conn.observer.get()
        {
            // grab latest rtt

            use noq_proto::PathId;
            if let Some(latency) = conn.conn.rtt(PathId::ZERO) {
                r.latency = latency;
            }
            return Some(ProbeReport::QadIpv6(r));
        }
        None
    }

    fn watch_v4(&self) -> impl n0_future::Stream<Item = Option<QadProbeReport>> + Unpin + use<> {
        let watcher = self.v4.as_ref().map(|(_url, conn)| conn.observer.watch());

        if let Some(watcher) = watcher {
            watcher.stream_updates_only().boxed()
        } else {
            n0_future::stream::empty().boxed()
        }
    }

    fn watch_v6(&self) -> impl n0_future::Stream<Item = Option<QadProbeReport>> + Unpin + use<> {
        let watcher = self.v6.as_ref().map(|(_url, conn)| conn.observer.watch());
        if let Some(watcher) = watcher {
            watcher.stream_updates_only().boxed()
        } else {
            n0_future::stream::empty().boxed()
        }
    }

    /// NectarLink patch: drops the kept connections this report must not reuse.
    ///
    /// A kept connection is reused only while it is open, its address family is still up,
    /// and it goes to the home relay (the one the last report preferred). A report that
    /// reuses a connection measures only that relay, so reusing one to another relay would
    /// move the home relay to it.
    fn retain_usable(&mut self, if_state: &IfStateDetails, home_relay: Option<&RelayUrl>) {
        Self::retain_if_usable(&mut self.v4, "v4", if_state.have_v4, home_relay);
        Self::retain_if_usable(&mut self.v6, "v6", if_state.have_v6, home_relay);
    }

    fn retain_if_usable(
        slot: &mut Option<(RelayUrl, QadConn)>,
        family: &str,
        family_up: bool,
        home_relay: Option<&RelayUrl>,
    ) {
        let Some((url, conn)) = slot.as_ref() else {
            return;
        };
        let close = if let Some(reason) = conn.conn.close_reason() {
            trace!(?url, "QAD {family} conn closed: {reason}");
            false
        } else if !family_up {
            debug!(?url, "QAD {family} conn dropped: no {family} connectivity");
            true
        } else if home_relay.is_some_and(|home| home != url) {
            debug!(
                ?url,
                ?home_relay,
                "QAD {family} conn dropped: not to the home relay"
            );
            true
        } else {
            return;
        };
        if let Some((_, conn)) = slot.take()
            && close
        {
            conn.conn
                .close(QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON);
        }
    }

    /// NectarLink patch: drops the kept connections that no longer answer.
    ///
    /// Both are checked at once, so a report waits for at most one ping round.
    async fn retain_answering(&mut self) {
        async fn check(slot: &mut Option<(RelayUrl, QadConn)>, family: &str) {
            let Some((url, conn)) = slot.as_mut() else {
                return;
            };
            if conn.answers().await {
                return;
            }
            debug!(?url, "QAD {family} conn dropped: no answer to a ping");
            if let Some((_, conn)) = slot.take() {
                conn.conn
                    .close(QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON);
            }
        }

        let Self { v4, v6 } = self;
        tokio::join!(check(v4, "v4"), check(v6, "v6"));
    }

    /// NectarLink patch: keeps a probe's connection if the slot is free, or if it goes to the
    /// home relay and the kept one doesn't. Closes whichever connection isn't kept.
    fn keep(
        slot: &mut Option<(RelayUrl, QadConn)>,
        url: RelayUrl,
        conn: QadConn,
        home_relay: Option<&RelayUrl>,
    ) {
        let takes_slot = match slot.as_ref() {
            None => true,
            Some((kept, _)) => home_relay == Some(&url) && home_relay != Some(kept),
        };
        if !takes_slot {
            conn.conn
                .close(QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON);
            return;
        }
        if let Some((_, old)) = slot.replace((url, conn)) {
            old.conn
                .close(QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON);
        }
    }
}

#[cfg(not(wasm_browser))]
#[derive(Debug)]
struct QadConn {
    conn: noq::Connection,
    observer: Watchable<Option<QadProbeReport>>,
    _handle: AbortOnDropHandle<Option<()>>,
    /// NectarLink patch: datagrams received on `conn` when it was last checked.
    rx_seen: u64,
}

#[cfg(not(wasm_browser))]
impl QadConn {
    /// NectarLink patch: whether this kept connection still answers.
    ///
    /// If anything came in since the last check (usually the answer to a keep-alive), it
    /// does. Otherwise this sends a PING and waits about three round trips for something to
    /// come back. A connection that died quietly (NAT mapping or relay gone) is then redialled
    /// at this report, not trusted until its idle timeout. If only the address changed, the
    /// relay sees the PING from the new one and its OBSERVED_ADDRESS reaches the observer.
    async fn answers(&mut self) -> bool {
        use noq_proto::PathId;

        /// QAD's initial RTT estimate (iroh-relay's `QuicClient`).
        const INITIAL_RTT: Duration = Duration::from_millis(111);
        /// QUIC's default `max_ack_delay`: how long the relay may hold back its ACK.
        const MAX_ACK_DELAY: Duration = Duration::from_millis(25);
        const MIN_WAIT: Duration = Duration::from_millis(250);
        const MAX_WAIT: Duration = Duration::from_secs(1);
        const POLL: Duration = Duration::from_millis(20);

        let seen = self.rx_seen;
        let answered = if self.conn.stats().udp_rx.datagrams > seen {
            true
        } else if self
            .conn
            .path(PathId::ZERO)
            .is_some_and(|path| path.ping().is_ok())
        {
            let rtt = self.conn.rtt(PathId::ZERO).unwrap_or(INITIAL_RTT);
            let deadline = Instant::now() + (rtt * 3 + MAX_ACK_DELAY).clamp(MIN_WAIT, MAX_WAIT);
            loop {
                time::sleep(POLL).await;
                if self.conn.stats().udp_rx.datagrams > seen {
                    break true;
                }
                if Instant::now() >= deadline {
                    break false;
                }
            }
        } else {
            false
        };
        self.rx_seen = self.conn.stats().udp_rx.datagrams;
        answered
    }
}

#[derive(Debug)]
struct Reports {
    /// Do a full relay scan, even if last is `Some`.
    next_full: bool,
    /// Some previous reports.
    prev: BTreeMap<Instant, Report>,
    /// Most recent report.
    last: Option<Report>,
    /// Time of last full (non-incremental) report.
    last_full: Instant,
}

impl Default for Reports {
    fn default() -> Self {
        Self {
            next_full: true,
            prev: Default::default(),
            last: Default::default(),
            last_full: Instant::now(),
        }
    }
}

impl Client {
    /// Creates a new net_report client.
    pub(crate) fn new(
        #[cfg(not(wasm_browser))] dns_resolver: DnsResolver,
        relay_map: RelayMap,
        opts: Options,
        metrics: Arc<Metrics>,
    ) -> Self {
        let probes = opts.as_protocols();

        #[cfg(not(wasm_browser))]
        let quic_client = opts
            .quic_config
            .map(|c| iroh_relay::quic::QuicClient::new(c.ep, c.client_config));

        #[cfg(not(wasm_browser))]
        let socket_state = SocketState {
            quic_client,
            dns_resolver,
            proxy_url: opts.proxy_url,
        };

        Client {
            #[cfg(not(wasm_browser))]
            socket_state,
            metrics,
            reports: Reports::default(),
            probes,
            relay_map,
            #[cfg(not(wasm_browser))]
            qad_conns: QadConns::default(),
            #[cfg(not(wasm_browser))]
            tls_config: opts.tls_config,
            captive_portal_check: opts.user_config.captive_portal_check,
        }
    }

    /// Generates a [`Report`].
    ///
    /// Look at [`Options`] for the different configuration options.
    pub(crate) async fn get_report(
        &mut self,
        if_state: IfStateDetails,
        is_major: bool,
        shutdown_token: CancellationToken,
    ) -> Report {
        let now = Instant::now();

        let mut do_full = is_major
            || self.reports.next_full
            || now.duration_since(self.reports.last_full) > FULL_REPORT_INTERVAL;

        debug!(%do_full, "net_report starting");

        // If the last report had a captive portal and reported no UDP access,
        // it's possible that we didn't get a useful net_report due to the
        // captive portal blocking us. If so, make this report a full (non-incremental) one.
        if !do_full
            && let Some(ref last) = self.reports.last
            && !last.has_udp()
            && last.captive_portal == Some(true)
        {
            do_full = true;
        }
        // NectarLink patch: the relay the last report preferred, read before a full report
        // forgets the last report. QAD connections are kept and reused only towards it.
        #[cfg(not(wasm_browser))]
        let home_relay = self
            .reports
            .last
            .as_ref()
            .and_then(|last| last.preferred_relay.clone());
        if do_full {
            self.reports.last = None; // causes ProbePlan::new below to do a full (initial) plan
            self.reports.next_full = false;
            self.reports.last_full = now;
            self.metrics.reports_full.inc();
        }
        self.metrics.reports.inc();

        let num_relays = self.relay_map.len();
        let enough_relays = std::cmp::min(num_relays, ENOUGH_ENDPOINTS);
        #[cfg(wasm_browser)]
        let if_state = IfStateDetails::default();
        #[cfg(not(wasm_browser))]
        let if_state = IfStateDetails {
            have_v4: if_state.have_v4,
            have_v6: if_state.have_v6,
        };

        let mut report = Report::default();

        // Start the reportgen client to start any needed probes
        let (actor, mut probe_rx) = reportgen::Client::new(
            self.reports.last.clone(),
            self.relay_map.clone(),
            self.probes.clone(),
            self.captive_portal_check,
            if_state.clone(),
            shutdown_token.child_token(),
            #[cfg(not(wasm_browser))]
            self.socket_state.clone(),
            #[cfg(not(wasm_browser))]
            self.tls_config.clone(),
        );

        #[cfg(not(wasm_browser))]
        let reports = self
            .spawn_qad_probes(
                &if_state,
                enough_relays,
                do_full,
                home_relay.as_ref(),
                shutdown_token.child_token(),
            )
            .await;

        #[cfg(not(wasm_browser))]
        for r in reports {
            report.update(&r);
        }

        if self.have_enough_reports(&if_state, do_full, num_relays, &report) {
            // check if we already have enough probes immediately after QAD returns
            trace!("have enough probe reports, aborting further probes");
            // shuts down the probes
            drop(actor);
        } else {
            #[cfg(not(wasm_browser))]
            let mut qad_v4_stream = self.qad_conns.watch_v4();
            #[cfg(wasm_browser)]
            let mut qad_v4_stream = n0_future::stream::empty::<Option<()>>();
            #[cfg(not(wasm_browser))]
            let mut qad_v6_stream = self.qad_conns.watch_v6();
            #[cfg(wasm_browser)]
            let mut qad_v6_stream = n0_future::stream::empty::<Option<()>>();

            loop {
                tokio::select! {
                    biased;

                    Some(Some(r)) = qad_v4_stream.next() => {
                        #[cfg(not(wasm_browser))]
                        {
                            trace!(?r, "new report from QAD V4");
                            report.update(&ProbeReport::QadIpv4(r));
                        }
                    }

                    Some(Some(r)) = qad_v6_stream.next() => {
                        #[cfg(not(wasm_browser))]
                        {
                            trace!(?r, "new report from QAD V6");
                            report.update(&ProbeReport::QadIpv6(r));
                        }
                    }

                    maybe_probe = probe_rx.recv() => {
                        let Some(probe_res) = maybe_probe else {
                            break;
                        };
                        match probe_res {
                            ProbeFinished::Regular(probe) => match probe {
                                Ok(probe) => {
                                    report.update(&probe);
                                    if self.have_enough_reports(&if_state, do_full, num_relays, &report) {
                                        trace!("have enough probe reports, aborting further probes");
                                        // shuts down the probes
                                        drop(actor);
                                        break;
                                    }
                                }
                                Err(err) => {
                                    trace!("probe failed: {:?}", err);
                                }
                            },
                            #[cfg(not(wasm_browser))]
                            ProbeFinished::CaptivePortal(portal) => {
                                report.captive_portal = portal;
                            }
                        }
                    }
                }
            }
        }
        self.add_report_history_and_set_preferred_relay(&mut report);
        debug!(
            ?report,
            duration = ?now.elapsed(),
            "net_report generated",
        );

        report
    }

    #[cfg(not(wasm_browser))]
    async fn spawn_qad_probes(
        &mut self,
        if_state: &IfStateDetails,
        enough_relays: usize,
        do_full: bool,
        home_relay: Option<&RelayUrl>,
        shutdown_token: CancellationToken,
    ) -> Vec<ProbeReport> {
        use tracing::{Instrument, info_span};

        let Some(ref quic_client) = self.socket_state.quic_client else {
            return Vec::new();
        };

        if do_full {
            // clear out existing connections if we are doing a full reset
            self.qad_conns.clear();
        }

        // NectarLink patch: besides closed connections, drop those whose address family went
        // away, those not to the home relay and those that no longer answer.
        self.qad_conns.retain_usable(if_state, home_relay);
        self.qad_conns.retain_answering().await;

        let v4_report = self.qad_conns.current_v4();
        let v6_report = self.qad_conns.current_v6();
        let needs_v4_probe = v4_report.is_none();
        let needs_v6_probe = v6_report.is_some() != if_state.have_v6;

        let mut reports = Vec::new();

        if let Some(report) = v4_report {
            reports.push(report);
        }
        if let Some(report) = v6_report {
            reports.push(report);
        }

        if !needs_v4_probe && !needs_v6_probe {
            return reports;
        }

        trace!("spawning QAD probes");

        // TODO: randomize choice?
        const MAX_RELAYS: usize = 5;

        let mut v4_buf = JoinSet::new();
        let cancel_v4 = shutdown_token.child_token();
        let mut v6_buf = JoinSet::new();
        let cancel_v6 = shutdown_token.child_token();

        let relays = self.relay_map.relays::<Vec<_>>();
        for relay in relays.into_iter().take(MAX_RELAYS) {
            if if_state.have_v4 && needs_v4_probe {
                trace!(?relay.url, "v4 QAD probe starting");
                let relay = relay.clone();
                let dns_resolver = self.socket_state.dns_resolver.clone();
                let quic_client = quic_client.clone();
                let relay_url = relay.url.clone();
                // NectarLink patch: the observer must outlive this round. It ends with the
                // connection (QadConn's AbortOnDropHandle) or at shutdown, not when the round
                // has enough answers.
                let inner_token = shutdown_token.child_token();
                v4_buf.spawn(
                    cancel_v4
                        .child_token()
                        .run_until_cancelled_owned(time::timeout(
                            PROBES_TIMEOUT,
                            run_probe_v4(relay, quic_client, dns_resolver, inner_token),
                        ))
                        .instrument(info_span!("QADv4", %relay_url)),
                );
            }
            if if_state.have_v6 && needs_v6_probe {
                trace!(?relay.url, "v6 QAD probe starting");
                let relay = relay.clone();
                let dns_resolver = self.socket_state.dns_resolver.clone();
                let quic_client = quic_client.clone();
                let relay_url = relay.url.clone();
                // NectarLink patch: the observer must outlive this round. It ends with the
                // connection (QadConn's AbortOnDropHandle) or at shutdown, not when the round
                // has enough answers.
                let inner_token = shutdown_token.child_token();
                v6_buf.spawn(
                    cancel_v6
                        .child_token()
                        .run_until_cancelled_owned(time::timeout(
                            PROBES_TIMEOUT,
                            run_probe_v6(relay, quic_client, dns_resolver, inner_token),
                        ))
                        .instrument(info_span!("QADv6", %relay_url)),
                );
            }
        }

        // We set _pending to true if at least one report was started for each category.
        // If we did not start any report for either category, _pending is set to false right away
        // (it "completed" in the sense that nothing will ever run). If we did start at least one report,
        // _pending is set to true, and will be set to false further down once the first task
        // completed.
        let mut ipv4_pending = !v4_buf.is_empty();
        let mut ipv6_pending = !v6_buf.is_empty();

        while !v4_buf.is_empty() || !v6_buf.is_empty() {
            // We early-abort the tasks once we have at least `enough_relays` reports,
            // and at least one ipv4 and one ipv6 report completed (if they were started, see comment above).

            if reports.len() >= enough_relays && !ipv4_pending && !ipv6_pending {
                debug!("enough probes: {}", reports.len());
                cancel_v4.cancel();
                cancel_v6.cancel();
                break;
            }

            tokio::select! {
                biased;

                _ = shutdown_token.cancelled() => {
                    trace!("qad report cancelled");
                    break;
                }

                val = v4_buf.join_next(), if !v4_buf.is_empty() => {
                    let span = info_span!("QADv4");
                    let _guard = span.enter();
                    ipv4_pending = false;
                    match val {
                        Some(Ok(Some(Ok(res)))) => {
                            match res {
                                Ok((r, conn)) => {
                                    debug!(?r, "probe report");
                                    let url = r.relay.clone();
                                    reports.push(ProbeReport::QadIpv4(r));
                                    // NectarLink patch: the home relay's connection may take the slot.
                                    QadConns::keep(&mut self.qad_conns.v4, url, conn, home_relay);
                                }
                                Err(err) => {
                                    debug!("probe failed: {err:#}");
                                }
                            }
                        }
                        Some(Err(err)) => {
                            if err.is_panic() {
                                panic!("probe panicked: {err:#}");
                            }
                            warn!("probe failed: {err:#}");
                        }
                        Some(Ok(None)) => {
                            debug!("probe canceled");
                        }
                        Some(Ok(Some(Err(time::Elapsed { .. })))) => {
                            debug!("probe timed out");
                        }
                        None => {
                            trace!("report canceled");
                        }
                    }
                }
                val = v6_buf.join_next(), if !v6_buf.is_empty() => {
                    let span = info_span!("QADv6");
                    let _guard = span.enter();
                    ipv6_pending = false;
                    match val {
                        Some(Ok(Some(Ok(res)))) => {
                            match res {
                                Ok((r, conn)) => {
                                    debug!(?r, "probe report");
                                    let url = r.relay.clone();
                                    reports.push(ProbeReport::QadIpv6(r));
                                    // NectarLink patch: the home relay's connection may take the slot.
                                    QadConns::keep(&mut self.qad_conns.v6, url, conn, home_relay);
                                }
                                Err(err) => {
                                    debug!("probe failed: {err:#}");
                                }
                            }
                        }
                        Some(Err(err)) => {
                            if err.is_panic() {
                                panic!("probe panicked: {err:#}");
                            }
                            warn!("probe failed: {err:#}");
                        }
                        Some(Ok(None)) => {
                            debug!("probe canceled");
                        }
                        Some(Ok(Some(Err(time::Elapsed { .. })))) => {
                            debug!("probe timed out");
                        }
                        None => {
                            trace!("report canceled");
                        }
                    }
                }
                else => {
                    break;
                }
            }
        }

        // make sure to cancel all outstanding reports
        v4_buf.abort_all();
        v6_buf.abort_all();

        reports
    }

    /// Check if we have enough information to consider the current report "good enough".
    fn have_enough_reports(
        &self,
        state: &IfStateDetails,
        do_full: bool,
        num_relays: usize,
        report: &Report,
    ) -> bool {
        #[cfg_attr(wasm_browser, allow(unused_mut))]
        let mut num_ipv4 = 0;
        #[cfg_attr(wasm_browser, allow(unused_mut))]
        let mut num_ipv6 = 0;
        let mut num_https = 0;
        for (typ, _, _) in report.relay_latency.iter() {
            match typ {
                #[cfg(not(wasm_browser))]
                Probe::QadIpv4 => {
                    num_ipv4 += 1;
                }
                #[cfg(not(wasm_browser))]
                Probe::QadIpv6 => {
                    num_ipv6 += 1;
                }
                Probe::Https => {
                    num_https += 1;
                }
            }
        }

        if do_full {
            // Full report, require more probes
            match (state.have_v4, state.have_v6) {
                (true, true) => {
                    // Both IPv4 and IPv6 are expected to be available
                    if num_ipv4 >= 2 && num_ipv6 >= 1 || num_ipv6 >= 2 && num_ipv4 >= 1 {
                        return true;
                    }
                }
                (true, false) => {
                    // Just Ipv4 is expected
                    if num_ipv4 >= 2 {
                        return true;
                    }
                }
                (false, true) => {
                    // Just Ipv6 is expected
                    if num_ipv6 >= 2 {
                        return true;
                    }
                }
                (false, false) => {}
            }
            if num_https >= num_relays {
                // If we have at least one https probe per relay, we are happy
                return true;
            }
            false
        } else {
            // Incremental reports, here the requirements are reduced further
            match (state.have_v4, state.have_v6) {
                (true, true) => {
                    // Both IPv4 and IPv6 are expected to be available
                    if num_ipv4 >= 1 && num_ipv6 >= 1 {
                        return true;
                    }
                }
                (true, false) => {
                    // Just Ipv4 is expected
                    if num_ipv4 >= 1 {
                        return true;
                    }
                }
                (false, true) => {
                    // Just Ipv6 is expected
                    if num_ipv6 >= 1 {
                        return true;
                    }
                }
                (false, false) => {}
            }
            if num_https >= num_relays {
                // If we have at least one https probe per relay, we are happy
                return true;
            }
            false
        }
    }

    /// Adds `r` to the set of recent Reports and mutates `r.preferred_relay` to contain the best recent one.
    fn add_report_history_and_set_preferred_relay(&mut self, r: &mut Report) {
        let mut prev_relay = None;
        if let Some(ref last) = self.reports.last {
            prev_relay.clone_from(&last.preferred_relay);

            // If we don't have new information, copy this from the last report
            if r.mapping_varies_by_dest_ipv4.is_none() {
                r.mapping_varies_by_dest_ipv4 = last.mapping_varies_by_dest_ipv4;
            }
            if r.mapping_varies_by_dest_ipv6.is_none() {
                r.mapping_varies_by_dest_ipv6 = last.mapping_varies_by_dest_ipv6;
            }
        }

        let now = Instant::now();
        const MAX_AGE: Duration = Duration::from_secs(5 * 60);

        // relay ID => its best recent latency in last MAX_AGE
        let mut best_recent = RelayLatencies::default();

        // chain the current report as we are still mutating it
        let prevs_iter = self
            .reports
            .prev
            .iter()
            .map(|(a, b)| -> (&Instant, &Report) { (a, b) });

        let mut to_remove = Vec::new();
        for (t, pr) in prevs_iter {
            if now.duration_since(*t) > MAX_AGE {
                to_remove.push(*t);
                continue;
            }
            best_recent.merge(&pr.relay_latency);
        }
        // merge in current run
        best_recent.merge(&r.relay_latency);

        for t in to_remove {
            self.reports.prev.remove(&t);
        }

        // Then, pick which currently-alive relay server from the
        // current report has the best latency over the past MAX_AGE.
        let mut best_any = Duration::default();
        let mut old_relay_cur_latency = Duration::default();
        {
            for (_, url, duration) in r.relay_latency.iter() {
                if Some(url) == prev_relay.as_ref() {
                    old_relay_cur_latency = duration;
                }
                if let Some(best) = best_recent.get(url)
                    && (r.preferred_relay.is_none() || best < best_any)
                {
                    best_any = best;
                    r.preferred_relay.replace(url.clone());
                }
            }

            // If we're changing our preferred relay but the old one's still
            // accessible and the new one's not much better, just stick with
            // where we are.
            if prev_relay.is_some()
                && r.preferred_relay != prev_relay
                && !old_relay_cur_latency.is_zero()
                && best_any > old_relay_cur_latency / 3 * 2
            {
                r.preferred_relay = prev_relay;
            }
        }

        self.reports.prev.insert(now, r.clone());
        self.reports.last = Some(r.clone());
    }
}

#[cfg(not(wasm_browser))]
async fn run_probe_v4(
    relay: Arc<RelayConfig>,
    quic_client: QuicClient,
    dns_resolver: DnsResolver,
    shutdown_token: CancellationToken,
) -> n0_error::Result<(QadProbeReport, QadConn), QadProbeError> {
    use noq_proto::PathId;

    let relay_addr = reportgen::get_relay_addr_ipv4(&dns_resolver, &relay)
        .await
        .map_err(|source| e!(QadProbeError::GetRelayAddr { source }))?;

    trace!(?relay_addr, "resolved relay server address");
    let host = relay
        .url
        .host_str()
        .ok_or_else(|| e!(QadProbeError::MissingHost))?;
    let conn = quic_client
        .create_conn(relay_addr.into(), host)
        .await
        .map_err(|source| e!(QadProbeError::Quic { source }))?;

    let mut watcher = conn.observed_external_addr();

    // wait for an addr
    let addr = watcher
        .next()
        .await
        .ok_or_else(|| e!(QadProbeError::ReceiverDropped))?;
    let report = QadProbeReport {
        relay: relay.url.clone(),
        addr: SocketAddr::new(addr.ip().to_canonical(), addr.port()),
        latency: conn.rtt(PathId::ZERO).unwrap_or_default(),
    };

    // NectarLink patch: the first address is the observer's too, so later reports can reuse
    // this connection instead of dialling every relay again.
    let observer = Watchable::new(Some(report.clone()));
    let rx_seen = conn.stats().udp_rx.datagrams;
    let endpoint = relay.url.clone();
    let handle = task::spawn(shutdown_token.run_until_cancelled_owned({
        let conn = conn.clone();
        let observer = observer.clone();
        async move {
            while let Some(val) = watcher.next().await {
                // if we've sent to an ipv4 address, but received an observed address
                // that is ivp6 then the address is an [IPv4-Mapped IPv6 Addresses](https://doc.rust-lang.org/beta/std/net/struct.Ipv6Addr.html#ipv4-mapped-ipv6-addresses)
                let val = SocketAddr::new(val.ip().to_canonical(), val.port());
                let latency = conn.rtt(PathId::ZERO).unwrap_or_default();
                observer
                    .set(Some(QadProbeReport {
                        relay: endpoint.clone(),
                        addr: val,
                        latency,
                    }))
                    .ok();
            }
        }
    }));
    let handle = AbortOnDropHandle::new(handle);

    Ok((
        report,
        QadConn {
            conn,
            observer,
            _handle: handle,
            rx_seen,
        },
    ))
}

#[cfg(not(wasm_browser))]
async fn run_probe_v6(
    relay: Arc<RelayConfig>,
    quic_client: QuicClient,
    dns_resolver: DnsResolver,
    shutdown_token: CancellationToken,
) -> n0_error::Result<(QadProbeReport, QadConn), QadProbeError> {
    use noq_proto::PathId;

    let relay_addr = reportgen::get_relay_addr_ipv6(&dns_resolver, &relay)
        .await
        .map_err(|source| e!(QadProbeError::GetRelayAddr { source }))?;

    trace!(?relay_addr, "resolved relay server address");
    let host = relay
        .url
        .host_str()
        .ok_or_else(|| e!(QadProbeError::MissingHost))?;
    let conn = quic_client
        .create_conn(relay_addr.into(), host)
        .await
        .map_err(|source| e!(QadProbeError::Quic { source }))?;

    let mut watcher = conn.observed_external_addr();

    // wait for an addr
    let addr = watcher
        .next()
        .await
        .ok_or_else(|| e!(QadProbeError::ReceiverDropped))?;
    let report = QadProbeReport {
        relay: relay.url.clone(),
        addr: SocketAddr::new(addr.ip().to_canonical(), addr.port()),
        latency: conn.rtt(PathId::ZERO).unwrap_or_default(),
    };

    // NectarLink patch: the first address is the observer's too, so later reports can reuse
    // this connection instead of dialling every relay again.
    let observer = Watchable::new(Some(report.clone()));
    let rx_seen = conn.stats().udp_rx.datagrams;
    let endpoint = relay.url.clone();
    let handle = task::spawn(shutdown_token.run_until_cancelled_owned({
        let observer = observer.clone();
        let conn = conn.clone();
        async move {
            while let Some(val) = watcher.next().await {
                // if we've sent to an ipv4 address, but received an observed address
                // that is ivp6 then the address is an [IPv4-Mapped IPv6 Addresses](https://doc.rust-lang.org/beta/std/net/struct.Ipv6Addr.html#ipv4-mapped-ipv6-addresses)
                let val = SocketAddr::new(val.ip().to_canonical(), val.port());
                let latency = conn.rtt(PathId::ZERO).unwrap_or_default();
                observer
                    .set(Some(QadProbeReport {
                        relay: endpoint.clone(),
                        addr: val,
                        latency,
                    }))
                    .ok();
            }
        }
    }));
    let handle = AbortOnDropHandle::new(handle);

    Ok((
        report,
        QadConn {
            conn,
            observer,
            _handle: handle,
            rx_seen,
        },
    ))
}

#[cfg(test)]
mod test_utils {
    //! Creates a relay server against which to perform tests

    use iroh_relay::{RelayConfig, RelayQuicConfig, server};

    pub(crate) async fn relay() -> (server::Server, RelayConfig) {
        let server = server::Server::spawn(server::testing::server_config())
            .await
            .expect("should serve relay");
        let quic = Some(RelayQuicConfig::new(
            server.quic_addr().expect("server should run quic").port(),
        ));
        let endpoint_desc =
            RelayConfig::new(server.https_url().expect("should work as relay"), quic);

        (server, endpoint_desc)
    }

    /// Create a [`crate::RelayMap`] of the given size.
    ///
    /// This function uses [`relay`]. Note that the returned map uses internal order that will
    /// often _not_ match the order of the servers.
    pub(crate) async fn relay_map(relays: usize) -> (Vec<server::Server>, crate::RelayMap) {
        let mut servers = Vec::with_capacity(relays);
        let mut endpoints = Vec::with_capacity(relays);
        for _ in 0..relays {
            let (relay_server, endpoint) = relay().await;
            servers.push(relay_server);
            endpoints.push(endpoint);
        }
        (servers, crate::RelayMap::from_iter(endpoints))
    }
}

#[cfg(all(test, with_crypto_provider))]
mod tests {
    use std::{
        net::{Ipv4Addr, SocketAddr},
        sync::atomic::{AtomicBool, Ordering},
    };

    use iroh_base::RelayUrl;
    use iroh_dns::dns::DnsResolver;
    use iroh_relay::{
        RelayQuicConfig,
        tls::{CaTlsConfig, default_provider},
    };
    use n0_error::{Result, StdResultExt};
    use n0_tracing_test::traced_test;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::net_report::probes::Probe;

    #[tokio::test(flavor = "multi_thread")]
    #[traced_test]
    async fn test_basic() -> Result<()> {
        let (server, relay) = test_utils::relay().await;
        let client_config = iroh_relay::tls::make_dangerous_client_config();
        let ep = noq::Endpoint::client(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0)).anyerr()?;
        let quic_addr_disc = QuicConfig {
            ep: ep.clone(),
            client_config,
            ipv4: true,
            ipv6: true,
        };
        let relay_map = RelayMap::from(relay);

        let resolver = DnsResolver::new();
        let tls_config = CaTlsConfig::insecure_skip_verify()
            .client_config(default_provider())
            .expect("infallible");
        let opts = Options::new(tls_config).quic_config(Some(quic_addr_disc.clone()));
        let mut client = Client::new(
            resolver.clone(),
            relay_map.clone(),
            opts.clone(),
            Default::default(),
        );
        let if_state = IfStateDetails::fake();

        // Note that the ProbePlan will change with each iteration.
        for i in 0..5 {
            let cancel = CancellationToken::new();
            println!("--round {i}");
            let r = client
                .get_report(if_state.clone(), false, cancel.child_token())
                .await;

            assert!(r.has_udp(), "want UDP");
            dbg!(&r);
            assert!(
                !r.relay_latency.is_empty(),
                "expected at least 1 key in RelayLatency; got none",
            );
            assert!(
                r.relay_latency.iter().next().is_some(),
                "expected key 1 in RelayLatency; got {:?}",
                r.relay_latency
            );
            assert!(r.global_v4.is_some(), "expected globalV4 set");
            assert!(r.preferred_relay.is_some(),);
            cancel.cancel();
        }

        drop(client);
        ep.wait_idle().await;
        server.shutdown().await?;

        Ok(())
    }

    #[tokio::test(flavor = "current_thread", start_paused = true)]
    async fn test_add_report_history_set_preferred_relay() -> Result {
        fn relay_url(i: u16) -> RelayUrl {
            format!("http://{i}.com").parse().unwrap()
        }

        // report returns a *Report from (relay host, Duration)+ pairs.
        fn report(a: impl IntoIterator<Item = (&'static str, u64)>) -> Option<Report> {
            let mut report = Report::default();
            for (s, d) in a {
                assert!(s.starts_with('d'), "invalid relay server key");
                let id: u16 = s[1..].parse().unwrap();
                report.relay_latency.update_relay(
                    relay_url(id),
                    Duration::from_secs(d),
                    Probe::QadIpv4,
                );
            }

            Some(report)
        }
        struct Step {
            /// Delay in seconds
            after: u64,
            r: Option<Report>,
        }
        struct Test {
            name: &'static str,
            steps: Vec<Step>,
            /// want PreferredRelay on final step
            want_relay: Option<RelayUrl>,
            // wanted len(c.prev)
            want_prev_len: usize,
        }

        let tests = [
            Test {
                name: "first_reading",
                steps: vec![Step {
                    after: 0,
                    r: report([("d1", 2), ("d2", 3)]),
                }],
                want_prev_len: 1,
                want_relay: Some(relay_url(1)),
            },
            Test {
                name: "with_two",
                steps: vec![
                    Step {
                        after: 0,
                        r: report([("d1", 2), ("d2", 3)]),
                    },
                    Step {
                        after: 1,
                        r: report([("d1", 4), ("d2", 3)]),
                    },
                ],
                want_prev_len: 2,
                want_relay: Some(relay_url(1)), // t0's d1 of 2 is still best
            },
            Test {
                name: "but_now_d1_gone",
                steps: vec![
                    Step {
                        after: 0,
                        r: report([("d1", 2), ("d2", 3)]),
                    },
                    Step {
                        after: 1,
                        r: report([("d1", 4), ("d2", 3)]),
                    },
                    Step {
                        after: 2,
                        r: report([("d2", 3)]),
                    },
                ],
                want_prev_len: 3,
                want_relay: Some(relay_url(2)), // only option
            },
            Test {
                name: "d1_is_back",
                steps: vec![
                    Step {
                        after: 0,
                        r: report([("d1", 2), ("d2", 3)]),
                    },
                    Step {
                        after: 1,
                        r: report([("d1", 4), ("d2", 3)]),
                    },
                    Step {
                        after: 2,
                        r: report([("d2", 3)]),
                    },
                    Step {
                        after: 3,
                        r: report([("d1", 4), ("d2", 3)]),
                    }, // same as 2 seconds ago
                ],
                want_prev_len: 4,
                want_relay: Some(relay_url(1)), // t0's d1 of 2 is still best
            },
            Test {
                name: "things_clean_up",
                steps: vec![
                    Step {
                        after: 0,
                        r: report([("d1", 1), ("d2", 2)]),
                    },
                    Step {
                        after: 1,
                        r: report([("d1", 1), ("d2", 2)]),
                    },
                    Step {
                        after: 2,
                        r: report([("d1", 1), ("d2", 2)]),
                    },
                    Step {
                        after: 3,
                        r: report([("d1", 1), ("d2", 2)]),
                    },
                    Step {
                        after: 10 * 60,
                        r: report([("d3", 3)]),
                    },
                ],
                want_prev_len: 1, // t=[0123]s all gone. (too old, older than 10 min)
                want_relay: Some(relay_url(3)), // only option
            },
            Test {
                name: "preferred_relay_hysteresis_no_switch",
                steps: vec![
                    Step {
                        after: 0,
                        r: report([("d1", 4), ("d2", 5)]),
                    },
                    Step {
                        after: 1,
                        r: report([("d1", 4), ("d2", 3)]),
                    },
                ],
                want_prev_len: 2,
                want_relay: Some(relay_url(1)), // 2 didn't get fast enough
            },
            Test {
                name: "preferred_relay_hysteresis_do_switch",
                steps: vec![
                    Step {
                        after: 0,
                        r: report([("d1", 4), ("d2", 5)]),
                    },
                    Step {
                        after: 1,
                        r: report([("d1", 4), ("d2", 1)]),
                    },
                ],
                want_prev_len: 2,
                want_relay: Some(relay_url(2)), // 2 got fast enough
            },
        ];
        let resolver = DnsResolver::new();
        let tls_config = CaTlsConfig::insecure_skip_verify()
            .client_config(default_provider())
            .expect("infallible");
        for mut tt in tests {
            println!("test: {}", tt.name);
            let relay_map = RelayMap::empty();
            let opts = Options::new(tls_config.clone());
            let mut client = Client::new(resolver.clone(), relay_map, opts, Default::default());
            for s in &mut tt.steps {
                // trigger the timer
                tokio::time::advance(Duration::from_secs(s.after)).await;
                client.add_report_history_and_set_preferred_relay(s.r.as_mut().unwrap());
            }
            let last_report = tt.steps.last().unwrap().r.clone().unwrap();
            let got = client.reports.prev.len();
            let want = tt.want_prev_len;
            assert_eq!(got, want, "prev length");
            let got = &last_report.preferred_relay;
            let want = &tt.want_relay;
            assert_eq!(got, want, "preferred_relay");
        }

        Ok(())
    }

    // NectarLink patch: tests for reusing the kept QAD connections.

    /// A net report client probing `relay_map` over IPv4 only.
    fn qad_client(relay_map: RelayMap, ep: &noq::Endpoint) -> Client {
        let quic_config = QuicConfig {
            ep: ep.clone(),
            client_config: iroh_relay::tls::make_dangerous_client_config(),
            ipv4: true,
            ipv6: false,
        };
        let tls_config = CaTlsConfig::insecure_skip_verify()
            .client_config(default_provider())
            .expect("infallible");
        let opts = Options::new(tls_config).quic_config(Some(quic_config));
        Client::new(DnsResolver::new(), relay_map, opts, Default::default())
    }

    fn qad_endpoint() -> Result<noq::Endpoint> {
        noq::Endpoint::client(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0)).anyerr()
    }

    fn v4_only() -> IfStateDetails {
        IfStateDetails {
            have_v4: true,
            have_v6: false,
        }
    }

    /// QAD connections the relay server has seen, one per dial.
    fn qad_dials(server: &iroh_relay::server::Server) -> u64 {
        server.metrics().server.qad_incoming.get()
    }

    fn kept_v4(client: &Client) -> Option<(RelayUrl, noq::Connection)> {
        client
            .qad_conns
            .v4
            .as_ref()
            .map(|(url, conn)| (url.clone(), conn.conn.clone()))
    }

    fn has_qad_v4(report: &Report) -> bool {
        report
            .relay_latency
            .iter()
            .any(|(probe, _, _)| matches!(probe, Probe::QadIpv4))
    }

    #[tokio::test(flavor = "multi_thread")]
    #[traced_test]
    async fn kept_qad_conn_is_reused() -> Result {
        let (server, relay) = test_utils::relay().await;
        let ep = qad_endpoint()?;
        let mut client = qad_client(RelayMap::from(relay), &ep);
        let shutdown = CancellationToken::new();

        let mut first_conn = None;
        for i in 0..4 {
            let r = client
                .get_report(v4_only(), false, shutdown.child_token())
                .await;
            assert!(r.global_v4.is_some(), "report {i}: want a QAD v4 address");
            let (_, conn) = kept_v4(&client).expect("a kept QAD v4 connection");
            let first = first_conn.get_or_insert_with(|| conn.stable_id());
            assert_eq!(
                conn.stable_id(),
                *first,
                "report {i}: want the same connection"
            );
        }
        assert_eq!(qad_dials(&server), 1, "four reports, one dial");

        shutdown.cancel();
        drop(client);
        ep.wait_idle().await;
        server.shutdown().await?;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread")]
    #[traced_test]
    async fn kept_qad_observer_outlives_round() -> Result {
        // Four relays: the round has enough answers after three and cancels the rest.
        let (servers, relay_map) = test_utils::relay_map(4).await;
        let ep = qad_endpoint()?;
        let mut client = qad_client(relay_map, &ep);
        let shutdown = CancellationToken::new();

        let r = client
            .get_report(v4_only(), false, shutdown.child_token())
            .await;
        assert!(r.global_v4.is_some(), "want a QAD v4 address");
        // Give an observer running under the round's token time to stop.
        time::sleep(Duration::from_millis(200)).await;
        let (_, kept) = client
            .qad_conns
            .v4
            .as_ref()
            .expect("a kept QAD v4 connection");
        assert!(
            !kept._handle.is_finished(),
            "the kept connection's observer must keep running after the round"
        );

        shutdown.cancel();
        drop(client);
        ep.wait_idle().await;
        for server in servers {
            server.shutdown().await?;
        }
        Ok(())
    }

    /// Why reuse is limited to the home relay: a report that only has the kept relay moves
    /// the home relay to it, however much faster the old home relay was.
    #[tokio::test(flavor = "current_thread", start_paused = true)]
    async fn report_with_only_the_kept_relay_moves_home() -> Result {
        let home: RelayUrl = "http://home.test".parse().unwrap();
        let kept: RelayUrl = "http://kept.test".parse().unwrap();
        let tls_config = CaTlsConfig::insecure_skip_verify()
            .client_config(default_provider())
            .expect("infallible");
        let opts = Options::new(tls_config);
        let mut client = Client::new(
            DnsResolver::new(),
            RelayMap::empty(),
            opts,
            Default::default(),
        );

        let mut full = Report::default();
        full.relay_latency
            .update_relay(home.clone(), Duration::from_millis(10), Probe::QadIpv4);
        full.relay_latency
            .update_relay(kept.clone(), Duration::from_millis(80), Probe::QadIpv4);
        client.add_report_history_and_set_preferred_relay(&mut full);
        assert_eq!(full.preferred_relay.as_ref(), Some(&home));

        tokio::time::advance(Duration::from_secs(25)).await;
        let mut reused = Report::default();
        reused
            .relay_latency
            .update_relay(kept.clone(), Duration::from_millis(80), Probe::QadIpv4);
        client.add_report_history_and_set_preferred_relay(&mut reused);
        assert_eq!(reused.preferred_relay.as_ref(), Some(&kept));
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread")]
    #[traced_test]
    async fn qad_reuse_follows_home_relay() -> Result {
        let (servers, relay_map) = test_utils::relay_map(2).await;
        let dials = |url: &RelayUrl| {
            let server = servers
                .iter()
                .find(|server| server.https_url().as_ref() == Some(url))
                .expect("a server for each relay");
            qad_dials(server)
        };
        let ep = qad_endpoint()?;
        let mut client = qad_client(relay_map.clone(), &ep);
        let shutdown = CancellationToken::new();

        // A full report keeps a connection to whichever relay answered first.
        client
            .get_report(v4_only(), false, shutdown.child_token())
            .await;
        let (kept_url, _) = kept_v4(&client).expect("a kept QAD v4 connection");
        let home = relay_map
            .relays::<Vec<_>>()
            .into_iter()
            .map(|relay| relay.url.clone())
            .find(|url| *url != kept_url)
            .expect("two relays");

        // Make the other relay home, and much the fastest lately.
        client
            .reports
            .last
            .as_mut()
            .expect("a last report")
            .preferred_relay = Some(home.clone());
        let mut fast = Report::default();
        fast.relay_latency
            .update_relay(home.clone(), Duration::from_micros(1), Probe::QadIpv4);
        client.reports.prev.insert(Instant::now(), fast);

        // The kept connection isn't to the home relay, so this report dials again and keeps
        // the home relay's connection. Reusing the kept one would move home to its relay.
        let home_dials = dials(&home);
        let r = client
            .get_report(v4_only(), false, shutdown.child_token())
            .await;
        assert_eq!(
            r.preferred_relay.as_ref(),
            Some(&home),
            "home must not move"
        );
        assert_eq!(
            dials(&home),
            home_dials + 1,
            "want a new dial to the home relay"
        );
        let (url, conn) = kept_v4(&client).expect("a kept QAD v4 connection");
        assert_eq!(url, home, "want the home relay's connection kept");

        // From now on it is reused.
        let r = client
            .get_report(v4_only(), false, shutdown.child_token())
            .await;
        assert_eq!(
            r.preferred_relay.as_ref(),
            Some(&home),
            "home must not move"
        );
        assert_eq!(dials(&home), home_dials + 1, "want no new dial");
        let (_, reused) = kept_v4(&client).expect("a kept QAD v4 connection");
        assert_eq!(
            reused.stable_id(),
            conn.stable_id(),
            "want the same connection"
        );

        shutdown.cancel();
        drop(client);
        ep.wait_idle().await;
        for server in servers {
            server.shutdown().await?;
        }
        Ok(())
    }

    /// Forwards UDP between one client and `target`, dropping everything while paused.
    async fn pausable_forwarder(
        target: SocketAddr,
    ) -> Result<(SocketAddr, Arc<AtomicBool>, AbortOnDropHandle<()>)> {
        let front = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .anyerr()?;
        let back = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .anyerr()?;
        back.connect(target).await.anyerr()?;
        let addr = front.local_addr().anyerr()?;
        let paused = Arc::new(AtomicBool::new(false));
        let forwarding = task::spawn({
            let paused = paused.clone();
            async move {
                let mut client = None;
                let mut from_client = vec![0u8; u16::MAX as usize];
                let mut from_target = vec![0u8; u16::MAX as usize];
                loop {
                    tokio::select! {
                        res = front.recv_from(&mut from_client) => {
                            let Ok((len, from)) = res else { continue };
                            client = Some(from);
                            if !paused.load(Ordering::Relaxed) {
                                back.send(&from_client[..len]).await.ok();
                            }
                        }
                        res = back.recv(&mut from_target) => {
                            let Ok(len) = res else { continue };
                            if let Some(to) = client
                                && !paused.load(Ordering::Relaxed)
                            {
                                front.send_to(&from_target[..len], to).await.ok();
                            }
                        }
                    }
                }
            }
        });
        Ok((addr, paused, AbortOnDropHandle::new(forwarding)))
    }

    #[tokio::test(flavor = "multi_thread")]
    #[traced_test]
    async fn dead_kept_qad_conn_is_redialled() -> Result {
        let (server, relay) = test_utils::relay().await;
        let quic_port = server.quic_addr().expect("server should run quic").port();
        let (forwarder, paused, _forwarding) =
            pausable_forwarder(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), quic_port)).await?;
        let relay = RelayConfig::new(relay.url, Some(RelayQuicConfig::new(forwarder.port())));
        let ep = qad_endpoint()?;
        let mut client = qad_client(RelayMap::from(relay), &ep);
        let shutdown = CancellationToken::new();

        let r = client
            .get_report(v4_only(), false, shutdown.child_token())
            .await;
        assert!(r.global_v4.is_some(), "want a QAD v4 address");
        // Let the handshake's last packets arrive, then count everything as seen, as if the
        // last report had checked the connection.
        time::sleep(Duration::from_millis(300)).await;
        let (_, kept) = client
            .qad_conns
            .v4
            .as_mut()
            .expect("a kept QAD v4 connection");
        kept.rx_seen = kept.conn.stats().udp_rx.datagrams;
        let dead = kept.conn.clone();

        // The path goes quiet: the kept connection must not be trusted.
        paused.store(true, Ordering::Relaxed);
        let r = client
            .get_report(v4_only(), false, shutdown.child_token())
            .await;
        assert!(
            r.global_v4.is_none(),
            "the dead connection's address must not be reported"
        );
        assert!(
            !has_qad_v4(&r),
            "the dead connection's latency must not be reported"
        );
        assert!(
            dead.close_reason().is_some(),
            "the dead connection must be closed"
        );
        assert!(
            kept_v4(&client).is_none(),
            "nothing to keep while the path is down"
        );

        // Once the path is back, the next report dials again.
        paused.store(false, Ordering::Relaxed);
        let r = client
            .get_report(v4_only(), false, shutdown.child_token())
            .await;
        assert!(r.global_v4.is_some(), "want a QAD v4 address again");
        let (_, conn) = kept_v4(&client).expect("a new kept QAD v4 connection");
        assert_ne!(conn.stable_id(), dead.stable_id(), "want a new connection");
        assert!(qad_dials(&server) >= 2, "want a second dial");

        shutdown.cancel();
        drop(client);
        ep.wait_idle().await;
        server.shutdown().await?;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread")]
    #[traced_test]
    async fn kept_qad_conn_dropped_when_its_family_goes() -> Result {
        // IPv4 here; the IPv6 connection goes through the same check.
        let (server, relay) = test_utils::relay().await;
        let ep = qad_endpoint()?;
        let mut client = qad_client(RelayMap::from(relay), &ep);
        let shutdown = CancellationToken::new();

        client
            .get_report(v4_only(), false, shutdown.child_token())
            .await;
        let (_, kept) = kept_v4(&client).expect("a kept QAD v4 connection");

        let no_ip = IfStateDetails {
            have_v4: false,
            have_v6: false,
        };
        let r = client
            .get_report(no_ip, false, shutdown.child_token())
            .await;
        assert!(r.global_v4.is_none(), "no IPv4 address without IPv4");
        assert!(!has_qad_v4(&r), "no QAD v4 latency without IPv4");
        assert!(
            kept_v4(&client).is_none(),
            "the kept connection must be dropped"
        );
        assert!(kept.close_reason().is_some(), "and closed");

        shutdown.cancel();
        drop(client);
        ep.wait_idle().await;
        server.shutdown().await?;
        Ok(())
    }
}
