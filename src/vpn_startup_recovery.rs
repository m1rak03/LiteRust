//! Pre-WebView recovery. A staged change cannot reach the stored vault until a
//! tunnel has successfully started. No action ever disables the VPN.
use crate::vpn::{self, Vault};
use std::io;

pub struct Recovery {
    candidate: Vault,
    private: bool,
    changed: bool,
}

impl Recovery {
    pub fn new(vault: &Vault, private: bool) -> Self {
        Self {
            candidate: vault.clone(),
            private,
            changed: false,
        }
    }

    pub fn candidate(&self) -> &Vault {
        &self.candidate
    }

    pub fn next_saved(&mut self) -> bool {
        if self.private || self.candidate.nodes.len() < 2 {
            return false;
        }
        self.candidate.selected = (self.candidate.selected + 1) % self.candidate.nodes.len();
        self.changed = true;
        true
    }

    /// The explicit Keys parser never performs a subscription request.
    /// Append rather than replace existing keys; select the first imported one.
    pub fn stage_keys(&mut self, input: &str) -> Result<(), &'static str> {
        if self.private || !self.candidate.enabled {
            return Err("VPN recovery is not available in this context");
        }
        let nodes = vpn::import_recovery_keys(input)?;
        let mut next = self.candidate.clone();
        let mut selected = None;
        for node in nodes {
            let index =
                if let Some(index) = next.nodes.iter().position(|n| n.outbound == node.outbound) {
                    index
                } else {
                    if next.nodes.len() >= vpn::MAX_NODES {
                        return Err("VPN list is full");
                    }
                    next.nodes.push(node);
                    next.nodes.len() - 1
                };
            selected.get_or_insert(index);
        }
        next.selected = selected.ok_or("No compatible VPN keys")?;
        self.candidate = next;
        self.changed = true;
        Ok(())
    }

    /// A failed start or save returns no tunnel; dropping it closes the owned
    /// engine. The caller must not replace its original vault on error.
    pub fn attempt<T>(
        &self,
        start: impl FnOnce(&Vault) -> io::Result<T>,
        save: impl FnOnce(&Vault) -> io::Result<()>,
    ) -> io::Result<T> {
        if !self.candidate.enabled {
            return Err(io::Error::other("VPN must remain enabled"));
        }
        let tunnel = start(&self.candidate)?;
        if self.changed && !self.private {
            save(&self.candidate)?;
        }
        Ok(tunnel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str =
        "vless://12345678-1234-1234-1234-123456789abc@example.com:443?security=tls&type=tcp#One";
    fn vault() -> Vault {
        Vault {
            enabled: true,
            nodes: vpn::parse_list(KEY).unwrap(),
            ..Default::default()
        }
    }
    #[test]
    fn failures_and_cancellation_do_not_change_saved_vault() {
        let original = vault();
        let encoded = serde_json::to_vec(&original).unwrap();
        let mut recovery = Recovery::new(&original, false);
        recovery
            .stage_keys(&KEY.replace("example.com", "example.net"))
            .unwrap();
        assert_eq!(recovery.candidate().nodes.len(), 2);
        assert!(recovery.candidate().enabled);
        let result = recovery.attempt::<()>(
            |_| Err(io::Error::other("failed")),
            |_| panic!("must not save failed tunnel"),
        );
        assert!(result.is_err());
        let result = recovery.attempt(|_| Ok(()), |_| Err(io::Error::other("save failed")));
        assert!(result.is_err());
        drop(recovery);
        assert_eq!(serde_json::to_vec(&original).unwrap(), encoded);
    }

    #[test]
    fn retry_and_private_never_save_and_subscription_rejected_locally() {
        let original = vault();
        let mut private = Recovery::new(&original, true);
        assert!(!private.next_saved());
        assert!(private.stage_keys(KEY).is_err());
        assert!(private
            .attempt(|_| Ok(()), |_| panic!("private save"))
            .is_ok());
        let mut recovery = Recovery::new(&original, false);
        use base64::Engine;
        for subscription in [
            "https://example.com/subscription".to_owned(),
            "happ://add/https://example.com/subscription".to_owned(),
            base64::engine::general_purpose::STANDARD.encode("https://example.com/subscription"),
        ] {
            assert!(recovery.stage_keys(&subscription).is_err());
        }
        assert!(vpn::import_recovery_keys("https://example.com:8443/").is_ok());
        assert!(recovery
            .attempt(|_| Ok(()), |_| panic!("unchanged save"))
            .is_ok());
        recovery
            .stage_keys(&KEY.replace("example.com", "example.net"))
            .unwrap();
        assert!(recovery
            .attempt(
                |_| Ok(()),
                |v| {
                    assert_eq!(v.nodes.len(), 2);
                    assert_eq!(v.selected, 1);
                    assert!(v.enabled);
                    Ok(())
                }
            )
            .is_ok());
        assert!(recovery.next_saved());
        assert_eq!(recovery.candidate().selected, 0);
    }
}
