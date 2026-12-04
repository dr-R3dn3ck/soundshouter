use rumqttd::{Broker, Config};
use config;

/// run embedded 'rumqttd' mqtt broker
/// configuration is entirely done in a configuration file
pub fn run_broker(conf: String) -> Result<(), String> {
    let config = config::Config::builder()
        .add_source(config::File::with_name(conf.as_str()))
        .build()
        .map_err(|e| format!("{}: {}", conf, e))?;

    let config: Config = config.try_deserialize().map_err(|e| format!("{}: {}", conf, e))?;

    let mut broker = Broker::new(config);

    broker.start().map_err(|e| e.to_string())
}
