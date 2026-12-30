//! On-disk VPN vault policy. The size limit applies to the final DPAPI blob,
//! not to an import document or its unencrypted JSON representation.
use crate::{profile, vpn::Vault};
use std::{fs, io, path::Path};

const MAX_STORED_BYTES: u64 = 2 * 1024 * 1024;
const TOO_LARGE: &str = "VPN-профиль превышает лимит";

pub(crate) fn validate(vault: &Vault) -> io::Result<()> {
    if vault.nodes.len() > crate::vpn::MAX_NODES || vault.enabled && vault.active().is_err() {
        return Err(io::Error::other("Некорректный VPN-профиль"));
    }
    Ok(())
}

/// Return None only for a missing file, not an existing unreadable vault.
pub(crate) fn read_ciphertext(root: &Path) -> io::Result<Option<Vec<u8>>> {
    match profile::read_limited(&root.join("vpn.dpapi"), MAX_STORED_BYTES) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            Err(io::Error::new(io::ErrorKind::InvalidData, TOO_LARGE))
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn replace_ciphertext(root: &Path, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() as u64 > MAX_STORED_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, TOO_LARGE));
    }
    fs::create_dir_all(root)?;
    profile::atomic_write(&root.join("vpn.dpapi"), bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_at_load_limit_survives_rejected_larger_replacement() {
        let root =
            std::env::temp_dir().join(format!("literust-vault-{}", profile::unique_id().unwrap()));
        assert!(read_ciphertext(&root).unwrap().is_none());
        let exact = vec![0x35; MAX_STORED_BYTES as usize];
        replace_ciphertext(&root, &exact).unwrap();
        let larger = vec![0x64; MAX_STORED_BYTES as usize + 1];
        assert_eq!(
            replace_ciphertext(&root, &larger).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(read_ciphertext(&root).unwrap().unwrap() == exact);
        fs::write(root.join("vpn.dpapi"), &larger).unwrap();
        assert_eq!(
            read_ciphertext(&root).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(fs::read(root.join("vpn.dpapi")).unwrap() == larger);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_loadable_vault_shapes_can_be_saved() {
        let mut vault = Vault::default();
        assert!(validate(&vault).is_ok()); // disabled with no nodes remains valid
        vault.enabled = true;
        assert!(validate(&vault).is_err());
        let node = crate::vpn::parse_link("socks5://127.0.0.1:1080").unwrap();
        vault.nodes = vec![node.clone(); crate::vpn::MAX_NODES];
        vault.selected = vault.nodes.len() - 1;
        assert!(validate(&vault).is_ok());
        vault.selected += 1;
        assert!(validate(&vault).is_err());
        vault.enabled = false;
        assert!(validate(&vault).is_ok()); // preserve previously valid disabled vaults
        vault.nodes.push(node);
        assert!(validate(&vault).is_err());
    }
}
