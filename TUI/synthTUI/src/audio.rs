use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct AudioDevice {
    pub id: Option<String>,
    pub label: String,
    pub backend: &'static str,
}

/// Lists local PipeWire output sinks suitable for Spotify Soloist's `-d <node.name>` flag.
pub fn list_audio_devices() -> Vec<AudioDevice> {
    let mut devices = vec![AudioDevice {
        id: None,
        label: "System Default Output".to_string(),
        backend: "PipeWire",
    }];

    if command_exists("pw-dump") {
        if let Ok(output) = Command::new("pw-dump").output() {
            if output.status.success() {
                if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&output.stdout) {
                    if let Some(arr) = json.as_array() {
                        for obj in arr {
                            let props = &obj["info"]["props"];
                            if props["media.class"].as_str() == Some("Audio/Sink") {
                                let name = props["node.name"].as_str();
                                let desc = props["node.description"]
                                    .as_str()
                                    .or_else(|| props["node.nick"].as_str())
                                    .or(name);
                                if let (Some(name), Some(desc)) = (name, desc) {
                                    devices.push(AudioDevice {
                                        id: Some(name.to_string()),
                                        label: desc.to_string(),
                                        backend: "PipeWire",
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    devices
}

fn command_exists(bin: &str) -> bool {
    Command::new("which")
        .arg(bin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
