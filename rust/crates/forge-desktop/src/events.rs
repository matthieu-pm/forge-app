//! Host events delivered to the renderer, matching the `HostEvent` union in
//! `apps/forge/src/host/forge-host.ts`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The single Tauri event channel, named like Electron's `forge:host:event`.
pub const HOST_EVENT: &str = "forge:host:event";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HostCommand {
    Find,
    OpenPreferences,
    NewTab,
    CloseTab,
    TabBack,
    TabForward,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum HostEvent {
    Navigate {
        path: String,
    },
    Command {
        command: HostCommand,
    },
    UpdateReady {
        version: String,
    },
    AuthReady,
    AuthSessionAdopted {
        #[serde(rename = "returnTo")]
        return_to: String,
    },
    AuthSignedOut,
    AuthError {
        message: String,
    },
    LocalAgentEvent {
        message: Value,
    },
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn serializes_the_renderer_host_event_union() {
        let cases = [
            (
                HostEvent::Navigate {
                    path: "/inbox".into(),
                },
                json!({ "type": "navigate", "path": "/inbox" }),
            ),
            (
                HostEvent::Command {
                    command: HostCommand::OpenPreferences,
                },
                json!({ "type": "command", "command": "open-preferences" }),
            ),
            (
                HostEvent::Command {
                    command: HostCommand::TabForward,
                },
                json!({ "type": "command", "command": "tab-forward" }),
            ),
            (
                HostEvent::UpdateReady {
                    version: "1.2.3".into(),
                },
                json!({ "type": "update-ready", "version": "1.2.3" }),
            ),
            (HostEvent::AuthReady, json!({ "type": "auth-ready" })),
            (
                HostEvent::AuthSessionAdopted {
                    return_to: "/".into(),
                },
                json!({ "type": "auth-session-adopted", "returnTo": "/" }),
            ),
            (
                HostEvent::AuthSignedOut,
                json!({ "type": "auth-signed-out" }),
            ),
            (
                HostEvent::AuthError {
                    message: "No".into(),
                },
                json!({ "type": "auth-error", "message": "No" }),
            ),
            (
                HostEvent::LocalAgentEvent {
                    message: json!({ "type": "runtime-event" }),
                },
                json!({ "type": "local-agent-event", "message": { "type": "runtime-event" } }),
            ),
        ];
        for (event, expected) in cases {
            assert_eq!(serde_json::to_value(&event).unwrap(), expected);
            assert_eq!(
                serde_json::from_value::<HostEvent>(expected).unwrap(),
                event
            );
        }
    }

    #[test]
    fn names_every_renderer_command() {
        let names: Vec<Value> = [
            HostCommand::Find,
            HostCommand::OpenPreferences,
            HostCommand::NewTab,
            HostCommand::CloseTab,
            HostCommand::TabBack,
            HostCommand::TabForward,
        ]
        .iter()
        .map(|command| serde_json::to_value(command).unwrap())
        .collect();
        assert_eq!(
            names,
            [
                "find",
                "open-preferences",
                "new-tab",
                "close-tab",
                "tab-back",
                "tab-forward"
            ]
            .map(Value::from)
        );
    }
}
