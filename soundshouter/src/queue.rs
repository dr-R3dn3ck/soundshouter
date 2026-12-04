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
    pub fn start(ip: String, port: u16, topic: String, credentials: Option<(String, String)>) -> Self {
        let mut options = MqttOptions::new(CLIENT_ID, ip, port);
        if let Some((user, password)) = credentials {
            options.set_credentials(user, password);
        }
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

    /// The connection to the broker is up.
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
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
            conf.queue.ip.to_string(), conf.queue.port, conf.queue.topic.clone(), conf.queue.credentials());
        rocket.manage(publisher)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::free_port;

    /// The broker stays open to the network (hardware buttons publish to it); a login
    /// in rumqttd.toml plus `[queue] username/password` is the way to lock it.
    #[rocket::async_test]
    async fn broker_with_login_refuses_anonymous_clients() {
        let dir = tempfile::tempdir().unwrap();
        let port = free_port();
        let conf = dir.path().join("rumqttd.toml");
        std::fs::write(&conf, format!(r#"id = 0
[router]
id = 0
max_connections = 100
max_outgoing_packet_count = 200
max_segment_size = 104857600
max_segment_count = 10

[v4.1]
name = "v4-1"
listen = "127.0.0.1:{port}"
next_connection_delay_ms = 1

[v4.1.connections]
connection_timeout_ms = 60000
max_payload_size = 20480
max_inflight_count = 100
dynamic_filters = true

[v4.1.connections.auth]
soundshouter = "geheim"
"#)).unwrap();
        let conf = conf.to_str().unwrap().to_string();
        std::thread::spawn(move || { let _ = crate::broker::run_broker(conf); });
        for _ in 0..100 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() { break; }
            time::sleep(Duration::from_millis(50)).await;
        }

        let anonymous = QueuePublisher::start("127.0.0.1".into(), port, "t".into(), None);
        let wrong = QueuePublisher::start("127.0.0.1".into(), port, "t".into(),
                                          Some(("soundshouter".into(), "falsch".into())));
        let known = QueuePublisher::start("127.0.0.1".into(), port, "t".into(),
                                          Some(("soundshouter".into(), "geheim".into())));
        assert_eq!(known.publish(1).await, Ok(()));
        assert!(known.is_connected());
        assert!(anonymous.publish(1).await.is_err());
        assert!(wrong.publish(1).await.is_err());
    }
}
