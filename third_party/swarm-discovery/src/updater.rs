use crate::{
    heard::{Heard, Known},
    Callback,
};
use acto::{AcTokioRuntime, ActoCell, ActoInput, ActoRef};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};
use tokio::time::sleep;

pub enum Input {
    Peers(Heard),
    GC,
    SizeSubscription(ActoRef<usize>),
}

fn gc(me: ActoRef<Input>, interval: Duration) {
    tokio::spawn(schedule_gc(me, interval));
}

async fn schedule_gc(me: ActoRef<Input>, interval: Duration) {
    sleep(interval).await;
    while !me.send(Input::GC) && !me.is_gone() {
        sleep(Duration::from_millis(10)).await;
    }
}

pub async fn updater(
    mut ctx: ActoCell<Input, AcTokioRuntime>,
    tau: Duration,
    phi: f32,
    mut callback: Callback,
) {
    let gc_interval = tau * 12345 / 9999;
    gc(ctx.me(), gc_interval);

    // NectarLink patch: what's known and for how long moved to `heard`.
    let mut known = Known::default();
    #[allow(clippy::mutable_key_type)]
    let mut subscribers = BTreeSet::<ActoRef<usize>>::new();
    while let ActoInput::Message(msg) = ctx.recv().await {
        match msg {
            Input::Peers(msg) => {
                let before = known.swarm_size();
                known.heard(msg, Instant::now(), &mut callback);
                if known.swarm_size() != before {
                    for sub in &subscribers {
                        sub.send(known.swarm_size());
                    }
                }
            }
            Input::GC => {
                gc(ctx.me(), gc_interval);
                if known.is_empty() {
                    continue;
                }
                known.collect(Instant::now(), tau, phi, &mut callback);
                for sub in &subscribers {
                    sub.send(known.swarm_size());
                }
            }
            Input::SizeSubscription(sub) => {
                subscribers.insert(sub);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{schedule_gc, Input};
    use acto::{AcTokio, AcTokioRuntime, ActoCell, ActoHandle, ActoInput, ActoRuntime};
    use std::time::Duration;
    use tokio::{sync::mpsc, time::timeout};

    #[tokio::test]
    async fn gc_stops_after_the_receiver_is_gone() {
        let runtime = AcTokio::from_handle("gc-test", tokio::runtime::Handle::current());
        let (gc_tx, mut gc_rx) = mpsc::unbounded_channel();
        let actor = runtime.spawn_actor(
            "updater",
            move |mut ctx: ActoCell<Input, AcTokioRuntime>| async move {
                if let ActoInput::Message(Input::GC) = ctx.recv().await {
                    gc_tx.send(()).unwrap();
                }
            },
        );

        schedule_gc(actor.me.clone(), Duration::from_millis(1)).await;
        timeout(Duration::from_secs(1), gc_rx.recv())
            .await
            .expect("GC was not received")
            .expect("GC observer was dropped");
        timeout(Duration::from_secs(1), actor.handle.join())
            .await
            .expect("actor did not terminate")
            .expect("actor panicked");

        timeout(
            Duration::from_millis(100),
            schedule_gc(actor.me, Duration::from_millis(1)),
        )
        .await
        .expect("GC kept retrying after actor termination");
    }
}
