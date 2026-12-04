//! Persistent MQTT connection used by the API to put sounds into the play queue.
//!
//! Before, `POST /api/v1/play/{id}` opened a new MQTT connection for every request
//! (connect, subscribe, publish, disconnect: ~2.4 ms, and concurrent requests with the
//! same client id were serialized by the broker). Now one client is created when the
//! Rocket instance ignites and its event loop runs as a background task that
//! reconnects automatically.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use log::{debug, warn};
use rocket::fairing::AdHoc;
use rocket::tokio::{task, time};
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS};

use crate::config::Config;

/// Client id of the API's queue connection (the audio player uses its own id).
const CLIENT_ID: &str = "soundshouter-api";
/// How long a publish waits for the broker connection before giving up.
const CONNECT_WAIT: Duration = Duration::from_secs(2);
/// Pause before the event loop tries to reconnect after an error.
const RECONNECT_DELAY: Duration = Duration::from_millis(500);

/// Shared handle to the API's MQTT connection, managed as Rocket state.
pub struct QueuePublisher {
    client: AsyncClient,
    topic: String,
    connected: Arc<AtomicBool>,
}

impl QueuePublisher {
    /// Creates the client and spawns its event loop. Must be called inside a Tokio runtime.
    pub fn start(ip: String, port: u16, topic: String) -> Self {
        let mut options = MqttOptions::new(CLIENT_ID, ip, port);
        options.set_keep_alive(Duration::from_secs(10));
        let (client, mut eventloop) = AsyncClient::new(options, 100);

        let connected = Arc::new(AtomicBool::new(false));
        let flag = connected.clone();
        task::spawn(async move {
            loop {
                match eventloop.poll().await {
                    Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                        debug!("[API] queue connected");
                        flag.store(true, Ordering::Release);
                    }
                    Ok(notification) => debug!("[API] queue: {:?}", notification),
                    Err(e) => {
                        if flag.swap(false, Ordering::AcqRel) {
                            warn!("[API] queue connection lost: {}", e);
                        }
                        time::sleep(RECONNECT_DELAY).await;
                    }
                }
            }
        });

        QueuePublisher { client, topic, connected }
    }

    /// Publishes the sound id (decimal text) on the queue topic. Waits up to
    /// [`CONNECT_WAIT`] for the connection (e.g. right after startup); fails if the
    /// broker is not reachable or the send buffer is full, so requests never hang.
    pub async fn publish(&self, id: u32) -> Result<(), String> {
        let deadline = time::Instant::now() + CONNECT_WAIT;
        while !self.connected.load(Ordering::Acquire) {
            if time::Instant::now() >= deadline {
                return Err("not connected to the queue".to_string());
            }
            time::sleep(Duration::from_millis(10)).await;
        }
        debug!("[API] sending to queue: {}", id);
        self.client
            .try_publish(self.topic.as_str(), QoS::AtLeastOnce, false, id.to_string().into_bytes())
            .map_err(|e| e.to_string())
    }
}

/// Starts the [`QueuePublisher`] for the managed [`Config`] when Rocket ignites
/// (so the event loop runs on Rocket's runtime).
pub fn fairing() -> AdHoc {
    AdHoc::on_ignite("MQTT queue publisher", |rocket| async move {
        let Some(conf) = rocket.state::<Config>() else {
            warn!("no config managed, queue publisher not started");
            return rocket;
        };
        let publisher = QueuePublisher::start(
            conf.queue.ip.to_string(), conf.queue.port, conf.queue.topic.clone());
        rocket.manage(publisher)
    })
}
