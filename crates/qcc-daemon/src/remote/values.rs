//! A paired device is told the names of agents' and MCP servers' variables and
//! headers, never their values: those are often keys, and would cross the network in
//! the clear. It saves the whole settings back, so what stands for a value says where
//! the value is kept, and is exchanged for it again.

use std::collections::HashMap;

use qcc_domain::McpTransport;
use qcc_protocol::methods::{HIDDEN_VALUE_PREFIX, Settings};

fn each_value(settings: &mut Settings, mut visit: impl FnMut(String, &mut String)) {
    for (provider, own) in &mut settings.providers {
        for (name, value) in &mut own.env {
            visit(format!("providers/{provider}/env/{name}"), value);
        }
    }
    for (server, own) in &mut settings.mcp_servers {
        let (kind, values) = match &mut own.transport {
            McpTransport::Stdio { env, .. } => ("env", env),
            McpTransport::Http { headers, .. } => ("headers", headers),
        };
        for (name, value) in values {
            visit(format!("mcp/{server}/{kind}/{name}"), value);
        }
    }
}

/// Replace every value with what stands for it.
pub(crate) fn conceal(settings: &mut Settings) {
    each_value(settings, |place, value| *value = format!("{HIDDEN_VALUE_PREFIX}{place}"));
}

/// Put the values of `stored` back into settings a device sent. A value it typed
/// stays as typed. What stands for a value may have moved to another name, as when
/// an MCP server was renamed.
pub(crate) fn reveal(settings: &mut Settings, stored: &Settings) -> Result<(), String> {
    let mut kept = HashMap::new();
    each_value(&mut stored.clone(), |place, value| {
        kept.insert(format!("{HIDDEN_VALUE_PREFIX}{place}"), value.clone());
    });
    let mut lost = None;
    each_value(settings, |place, value| {
        // Anywhere in it: one typed onto the end of what stands for a value is
        // neither the old value nor a new one.
        if value.contains(HIDDEN_VALUE_PREFIX) {
            match kept.get(value) {
                Some(stored) => value.clone_from(stored),
                None => lost = Some(place),
            }
        }
    });
    match lost {
        Some(place) => Err(format!(
            "the value of {place} is hidden from this device and cannot be kept: type it again"
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use qcc_domain::ProviderId;
    use qcc_protocol::methods::{McpServerSettings, ProviderSettings};

    use super::*;

    fn settings(key: &str, server: &str, header: &str) -> Settings {
        let mut settings = Settings::default();
        let mut provider = ProviderSettings::default();
        provider.env.insert("API_KEY".into(), key.into());
        settings.providers.insert(ProviderId::new("codex"), provider);
        let transport = McpTransport::Http {
            url: "https://x/mcp".into(),
            headers: [("Authorization".to_owned(), header.to_owned())].into(),
        };
        settings
            .mcp_servers
            .insert(server.into(), McpServerSettings { transport, oauth: None, disabled: false });
        settings
    }

    #[test]
    fn what_stands_for_a_value_brings_it_back() {
        let stored = settings("sk-1", "docs", "Bearer 2");
        let mut shown = stored.clone();
        conceal(&mut shown);
        let text = serde_json::to_string(&shown).unwrap();
        assert!(!text.contains("sk-1") && !text.contains("Bearer 2"), "{text}");

        let mut saved = shown.clone();
        reveal(&mut saved, &stored).unwrap();
        assert_eq!(saved, stored);

        // The server renamed, and a new key typed.
        let server = shown.mcp_servers.remove("docs").unwrap();
        shown.mcp_servers.insert("manual".into(), server);
        shown.providers.get_mut(&ProviderId::new("codex")).unwrap().env =
            [("API_KEY".to_owned(), "sk-3".to_owned())].into();
        reveal(&mut shown, &stored).unwrap();
        assert_eq!(shown, settings("sk-3", "manual", "Bearer 2"));
    }

    #[test]
    fn what_cannot_be_brought_back_is_never_saved() {
        let stored = settings("sk-1", "docs", "Bearer 2");
        let mut shown = stored.clone();
        conceal(&mut shown);
        assert!(reveal(&mut shown.clone(), &Settings::default()).is_err());

        let env = &mut shown.providers.get_mut(&ProviderId::new("codex")).unwrap().env;
        env.get_mut("API_KEY").unwrap().push('x');
        let error = reveal(&mut shown, &stored).unwrap_err();
        assert!(error.contains("providers/codex/env/API_KEY"), "{error}");
    }
}
