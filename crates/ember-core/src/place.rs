//! Where a character's conversation goes, judged by the engine's address and the model's
//! name rather than by the engine's type: a "local" engine can point anywhere.

use std::net::IpAddr;

use serde::Serialize;

use crate::engine::EngineConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    ThisComputer,
    /// Another device on the same private network.
    Network,
    Internet,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub place: Place,
    /// Who receives the messages, e.g. "OpenRouter".
    pub name: String,
    /// The address they are sent to; empty when it can't be read from the engine's URL.
    pub host: String,
}

/// Where messages go when this engine runs `model` (empty: the engine's default model).
pub fn destination(cfg: &EngineConfig, model: &str) -> Destination {
    let model = if model.trim().is_empty() {
        cfg.default_model.trim()
    } else {
        model.trim()
    };
    let host = reqwest::Url::parse(cfg.base_url.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_lowercase))
        .unwrap_or_default();
    let place = if cfg.kind.is_cloud() {
        Place::Internet
    } else {
        place_of(&host)
    };
    if place != Place::Internet && is_ollama_cloud(model) {
        return Destination {
            place: Place::Internet,
            name: "Ollama Cloud".into(),
            host: "ollama.com".into(),
        };
    }
    Destination {
        place,
        name: cfg.name.clone(),
        host,
    }
}

/// Ollama runs models tagged `cloud` (`gemma4:cloud`, `gpt-oss:120b-cloud`) on its own
/// servers, even though the app talks to the Ollama on this computer.
fn is_ollama_cloud(model: &str) -> bool {
    model
        .rsplit_once(':')
        .is_some_and(|(_, tag)| tag == "cloud" || tag.ends_with("-cloud"))
}

/// An address that can't be read counts as the internet, so the label never promises too much.
fn place_of(host: &str) -> Place {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host == "localhost" || host.ends_with(".localhost") {
        return Place::ThisComputer;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => match ip.to_canonical() {
            ip if ip.is_loopback() || ip.is_unspecified() => Place::ThisComputer,
            IpAddr::V4(v4) if v4.is_private() || v4.is_link_local() => Place::Network,
            IpAddr::V6(v6) if v6.is_unique_local() || v6.is_unicast_link_local() => Place::Network,
            _ => Place::Internet,
        },
        Err(_) if host.ends_with(".local") || (!host.is_empty() && !host.contains('.')) => {
            Place::Network
        }
        Err(_) => Place::Internet,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{cloud_presets, presets, EngineKind};

    fn at(url: &str) -> Place {
        let mut e = presets().remove(0);
        e.kind = EngineKind::Custom;
        e.base_url = url.into();
        destination(&e, "").place
    }

    #[test]
    fn presets_are_where_they_say() {
        for e in presets() {
            assert_eq!(destination(&e, "").place, Place::ThisComputer, "{}", e.name);
        }
        for e in cloud_presets() {
            assert_eq!(destination(&e, "").place, Place::Internet, "{}", e.name);
        }
    }

    #[test]
    fn judges_the_address_not_the_type() {
        for u in [
            "http://localhost:1234/v1",
            "http://127.0.0.2/v1",
            "http://[::1]:8080/v1",
            "http://0.0.0.0:8080",
        ] {
            assert_eq!(at(u), Place::ThisComputer, "{u}");
        }
        for u in [
            "http://192.168.1.20:1234/v1",
            "http://10.0.0.5",
            "http://my-pc:11434/v1",
            "http://my-pc.local/v1",
            "http://[fd00::1]/v1",
        ] {
            assert_eq!(at(u), Place::Network, "{u}");
        }
        for u in [
            "https://my-gpu.example.com/v1",
            "http://8.8.8.8/v1",
            "https://127.0.0.1.example.com/v1",
            "https://localhost@example.com/v1",
            "not a url",
            "",
        ] {
            assert_eq!(at(u), Place::Internet, "{u}");
        }
    }

    #[test]
    fn ollama_cloud_models_leave_the_computer() {
        let mut e = presets()
            .into_iter()
            .find(|e| e.kind == EngineKind::Ollama)
            .unwrap();
        for m in ["gemma4:cloud", "gpt-oss:120b-cloud"] {
            let d = destination(&e, m);
            assert_eq!(
                (d.place, d.name.as_str()),
                (Place::Internet, "Ollama Cloud"),
                "{m}"
            );
        }
        for m in ["qwen3:4b", "cloud-writer:7b", "cloud"] {
            assert_eq!(destination(&e, m).place, Place::ThisComputer, "{m}");
        }
        e.default_model = "gemma4:cloud".into();
        assert_eq!(destination(&e, "").place, Place::Internet);
        assert_eq!(destination(&e, "qwen3:4b").place, Place::ThisComputer);
    }
}
