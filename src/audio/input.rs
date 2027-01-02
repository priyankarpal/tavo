//! Check the selected recording source without opening the microphone.
use std::process::Command;

use serde_json::Value;

pub const HELP: &str =
    "Connect a microphone or select an input device in Sound Settings, then try again.";

// Probe on every press so plugging in a microphone doesn't require a restart.
// If introspection isn't supported, let the recorder try as before.
pub fn available() -> Option<bool> {
    pulse_available().or_else(|| {
        let dump = query(&["pw-dump"])?;
        let objects: Value = serde_json::from_slice(&dump).ok()?;
        Some(pipewire_available(objects.as_array()?))
    })
}

fn query(args: &[&str]) -> Option<Vec<u8>> {
    // A stalled audio server must not block the hotkey loop indefinitely.
    let output = Command::new("timeout")
        .arg("1s")
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

fn pulse_available() -> Option<bool> {
    let default = String::from_utf8(query(&["pactl", "get-default-source"])?).ok()?;
    let list = query(&["pactl", "--format=json", "list", "sources"])?;
    let sources: Value = serde_json::from_slice(&list).ok()?;
    Some(pulse_source_available(sources.as_array()?, default.trim()))
}

fn pulse_source_available(sources: &[Value], default: &str) -> bool {
    sources.iter().any(|source| {
        if source["name"] != default
            || default.ends_with(".monitor")
            || source["properties"]["device.class"] == "monitor"
        {
            return false;
        }

        // Idle devices are often SUSPENDED. Only reject a port when the
        // server explicitly reports it unplugged, not when detection is unknown.
        let ports = source["ports"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let unplugged = |port: &Value| port["availability"] == "not available";
        match ports.iter().find(|p| p["name"] == source["active_port"]) {
            Some(active) => !unplugged(active),
            None => ports.is_empty() || !ports.iter().all(unplugged),
        }
    })
}

fn pipewire_available(objects: &[Value]) -> bool {
    let default = objects
        .iter()
        .filter(|o| o["props"]["metadata.name"] == "default")
        .filter_map(|o| o["metadata"].as_array())
        .flatten()
        .find(|entry| entry["key"] == "default.audio.source")
        .and_then(|entry| entry["value"]["name"].as_str());

    objects.iter().any(|node| {
        let props = &node["info"]["props"];
        if node["type"] != "PipeWire:Interface:Node"
            || !matches!(
                props["media.class"].as_str(),
                Some("Audio/Source" | "Audio/Source/Virtual")
            )
            || default.is_some_and(|name| props["node.name"] != name)
        {
            return false;
        }

        // An ALSA source node can survive unplugging every input on its card.
        // USB and virtual microphones need not have physical routes at all.
        let Some(card) = objects.iter().find(|o| o["id"] == props["device.id"]) else {
            return true;
        };
        let params = &card["info"]["params"];
        let profile = &props["card.profile.device"];
        if let Some(active) = params["Route"].as_array().and_then(|routes| {
            routes
                .iter()
                .find(|r| r["direction"] == "Input" && r["device"] == *profile)
        }) {
            return active["available"] != "no";
        }
        let mut routes = params["EnumRoute"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| {
                r["direction"] == "Input"
                    && r["devices"]
                        .as_array()
                        .is_some_and(|ids| ids.contains(profile))
            })
            .peekable();
        routes.peek().is_none() || routes.any(|r| r["available"] != "no")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pulse_rejects_missing_sources_and_speaker_monitors() {
        let sources = [json!({"name": "speakers.monitor"}), json!({"name": "usb"})];
        assert!(!pulse_source_available(&[], "mic"));
        assert!(!pulse_source_available(&sources, "mic"));
        assert!(!pulse_source_available(&sources, "speakers.monitor"));
        assert!(pulse_source_available(&sources, "usb"));
    }

    #[test]
    fn pulse_checks_the_selected_port_and_recovers_on_reconnect() {
        let mut sources = [json!({
            "name": "analog", "state": "SUSPENDED", "active_port": "front",
            "ports": [
                {"name": "front", "availability": "not available"},
                {"name": "rear", "availability": "available"}
            ]
        })];
        assert!(!pulse_source_available(&sources, "analog"));
        sources[0]["ports"][0]["availability"] = json!("available");
        assert!(pulse_source_available(&sources, "analog"));
        sources[0]["ports"][0]["availability"] = json!("availability unknown");
        assert!(pulse_source_available(&sources, "analog"));
    }

    #[test]
    fn pipewire_ignores_sinks_and_accepts_idle_sources_without_ports() {
        let sink = json!({"type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Audio/Sink"}}});
        assert!(!pipewire_available(&[sink]));
        let mic = json!({"type": "PipeWire:Interface:Node", "info": {
            "state": "suspended", "props": {"media.class": "Audio/Source", "node.name": "usb"}
        }});
        assert!(pipewire_available(&[mic]));
    }

    #[test]
    fn pipewire_checks_the_default_source_and_its_own_routes() {
        let mut objects = [
            json!({"props": {"metadata.name": "default"}, "metadata": [
                {"key": "default.audio.source", "value": {"name": "analog"}}
            ]}),
            json!({"type": "PipeWire:Interface:Node", "info": {"props": {
                "media.class": "Audio/Source", "node.name": "analog",
                "device.id": 44, "card.profile.device": 0
            }}}),
            json!({"type": "PipeWire:Interface:Node", "info": {"props": {
                "media.class": "Audio/Source", "node.name": "usb"
            }}}),
            json!({"id": 44, "info": {"params": {"EnumRoute": [
                {"direction": "Input", "devices": [0], "available": "no"},
                {"direction": "Input", "devices": [1], "available": "yes"}
            ]}}}),
        ];
        assert!(!pipewire_available(&objects));
        objects[3]["info"]["params"]["Route"] = json!([
            {"direction": "Input", "device": 0, "available": "yes"}
        ]);
        assert!(pipewire_available(&objects));
    }
}
