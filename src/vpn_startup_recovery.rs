//! Pre-WebView recovery. A staged change cannot reach the stored vault until a
//! tunnel has successfully started. No action ever disables the VPN.
use crate::vpn::{self, Vault};
use std::io;

pub struct Recovery<'a> {
    saved: &'a Vault,
    last_saved: usize,
    candidate: Vault,
    private: bool,
}

impl<'a> Recovery<'a> {
    pub fn new(vault: &'a Vault, private: bool) -> Self {
        Self {
            saved: vault,
            last_saved: vault.selected,
            candidate: vault.clone(),
            private,
        }
    }

    pub fn candidate(&self) -> &Vault {
        &self.candidate
    }

    pub fn next_saved(&mut self) -> bool {
        // Only traverse the saved inventory. A previous rejected paste was
        // a proposed route, not consent to retain those keys indefinitely.
        let count = self.saved.nodes.len();
        if self.private
            || !self.saved.enabled
            || count == 0
            || (count == 1 && self.candidate.selected == 0)
        {
            return false;
        }
        self.last_saved = self
            .last_saved
            .checked_add(1)
            .filter(|&next| next < count)
            .unwrap_or(0);
        self.candidate = self.saved.clone();
        self.candidate.selected = self.last_saved;
        true
    }

    /// The explicit Keys parser never performs a subscription request.
    /// Append rather than replace existing keys; select the first imported one.
    pub fn stage_keys(&mut self, input: &str) -> Result<(), &'static str> {
        if self.private || !self.candidate.enabled {
            return Err("VPN recovery is not available in this context");
        }
        let nodes = vpn::import_recovery_keys(input)?;
        // Keep each paste as a separate transaction. A parse/capacity failure
        // leaves the current Retry target alone; a valid paste replaces it.
        let mut next = self.saved.clone();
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
        if next.selected < self.saved.nodes.len() {
            self.last_saved = next.selected;
        }
        self.candidate = next;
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
        // All routes start from saved, and can only change the selection or
        // append nodes. A round trip back to the original route needs no write.
        if !self.private
            && (self.candidate.selected != self.saved.selected
                || self.candidate.nodes.len() != self.saved.nodes.len())
        {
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

    #[test]
    fn another_import_replaces_only_the_uncommitted_attempt() {
        let mut original = vault();
        for n in 1..vpn::MAX_NODES - 1 {
            let key = KEY.replace("example.com", &format!("saved{n}.example"));
            original.nodes.push(vpn::parse_link(&key).unwrap());
        }
        let mut recovery = Recovery::new(&original, false);
        recovery
            .stage_keys(&KEY.replace("example.com", "unsaved.example"))
            .unwrap();
        let failed = serde_json::to_vec(recovery.candidate()).unwrap();
        assert!(recovery
            .attempt::<()>(
                |_| Err(io::Error::other("unavailable")),
                |_| panic!("failed startup must not write")
            )
            .is_err());
        // A declined/invalid replacement leaves the prior choice available for
        // an explicit Retry, but a new valid paste must not accumulate it.
        assert!(recovery.stage_keys("not a key").is_err());
        assert_eq!(serde_json::to_vec(recovery.candidate()).unwrap(), failed);
        let key = KEY.replace("example.com", "requested.example");
        recovery.stage_keys(&key).unwrap();
        recovery
            .attempt(
                |_| Ok(()),
                |saved| {
                    assert_eq!(saved.nodes.len(), vpn::MAX_NODES);
                    assert_eq!(saved.selected, original.nodes.len());
                    assert_eq!(
                        saved.active().unwrap().outbound,
                        vpn::parse_link(&key).unwrap().outbound
                    );
                    assert_eq!(
                        serde_json::to_vec(&saved.nodes[..original.nodes.len()]).unwrap(),
                        serde_json::to_vec(&original.nodes).unwrap()
                    );
                    Ok(())
                },
            )
            .unwrap();
    }

    #[test]
    fn next_uses_saved_servers_only_and_does_not_rewrite_original_choice() {
        let mut original = vault();
        original
            .nodes
            .push(vpn::parse_link(&KEY.replace("example.com", "second.example")).unwrap());
        let mut recovery = Recovery::new(&original, false);
        recovery
            .stage_keys(&KEY.replace("example.com", "unsaved.example"))
            .unwrap();
        assert!(recovery
            .attempt::<()>(|_| Err(io::Error::other("failed")), |_| panic!())
            .is_err());
        assert!(recovery.next_saved());
        assert_eq!(recovery.candidate().selected, 1);
        assert_eq!(
            serde_json::to_vec(&recovery.candidate().nodes).unwrap(),
            serde_json::to_vec(&original.nodes).unwrap()
        );
        assert!(recovery.next_saved());
        assert_eq!(recovery.candidate().selected, original.selected);
        assert!(recovery
            .attempt(|_| Ok(()), |_| panic!("same selection must not write"))
            .is_ok());
        recovery.stage_keys(KEY).unwrap();
        assert!(recovery
            .attempt(|_| Ok(()), |_| panic!("identical key must not write"))
            .is_ok());
    }
}
