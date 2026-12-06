use std::sync::Arc;
use std::thread;
use log::error;
use crate::audio_player::AudioPlayer;
use crate::broker::run_broker;
use crate::api::run_api;
use crate::config::Config;
use crate::control::Control;

/// Runs broker, audio player and API. Returns when the API has shut down.
pub fn run(broker_conf: String, config: Config) {
    // pause state, shared by the API (admin buttons) and the audio player
    let control = Arc::new(Control::default());

    if config.queue.active {
        thread::spawn(move || {
            if let Err(e) = run_broker(broker_conf) {
                error!("MQTT broker stopped: {}", e);
            }
        });
    }

    let limits = config.player();
    let player = AudioPlayer {
        db_url: config.general.db_uri.clone(),
        sound_dir: config.general.sound_file_path.clone(),
        queue_topic: config.queue.topic.clone(),
        queue_ip: config.queue.ip.to_string(),
        queue_port: config.queue.port,
        queue_credentials: config.queue.credentials(),
        control: control.clone(),
        max_concurrent: limits.max_concurrent,
        max_per_second: limits.max_per_second,
        ..AudioPlayer::default()
    };
    thread::spawn(move || player.poll_queue());

    // broker and player threads end with the process
    if let Err(e) = run_api(config, control) {
        error!("API stopped: {}", e);
    }
}
