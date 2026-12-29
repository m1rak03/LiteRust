//! Admission for an already prepared, signed Microsoft Fixed Runtime fixture.
//! No download, extraction, ACL edits, install, global override or fallback.
use crate::gate::{fixed_request, lower_hex, parse_manifest, safe_part};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::{
    env, fs,
    io::{Read, Seek, SeekFrom},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows::{core::PCWSTR, Win32::Security::Cryptography::*};
type R<T> = Result<T, Box<dyn std::error::Error>>;
const REPARSE: u32 = 0x400;
const TRUST_CHECK: &str = include_str!("verify-prepared-runtime.ps1");

fn hosted() -> bool {
    [
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("RUNNER_OS", "Windows"),
        ("RUNNER_ARCH", "X64"),
    ]
    .iter()
    .all(|(n, v)| env::var(n).as_deref() == Ok(*v))
        && cfg!(target_arch = "x86_64")
}
fn no_override() -> bool {
    !env::vars_os().any(|(k, _)| {
        let k = k.to_string_lossy().to_ascii_uppercase();
        k.starts_with("WEBVIEW2_") || k.starts_with("COREWEBVIEW2_")
    })
}
fn plain_metadata(path: &Path) -> R<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_attributes() & REPARSE != 0 {
        return Err("reparse point in prepared fixture".into());
    }
    Ok(meta)
}
fn no_reparse_ancestors(path: &Path) -> R<()> {
    for p in path.ancestors() {
        if !p.as_os_str().is_empty() {
            plain_metadata(p)?;
        }
    }
    Ok(())
}
fn check_file(path: &Path) -> R<fs::Metadata> {
    no_reparse_ancestors(path)?;
    let m = plain_metadata(path)?;
    if !m.is_file() {
        return Err("prepared payload member not a regular file".into());
    }
    Ok(m)
}
fn canonical_plain(path: &Path) -> R<PathBuf> {
    no_reparse_ancestors(path)?;
    let c = path.canonicalize()?;
    let s = c.to_str().ok_or("non-Unicode canonical fixture path")?;
    let p = s.strip_prefix(r"\\?\").unwrap_or(s);
    if !path
        .to_str()
        .is_some_and(|before| before.eq_ignore_ascii_case(p))
    {
        return Err("canonical fixture path unexpectedly differs".into());
    }
    Ok(PathBuf::from(p))
}
struct Algorithm(BCRYPT_ALG_HANDLE);
impl Drop for Algorithm {
    fn drop(&mut self) {
        unsafe {
            let _ = BCryptCloseAlgorithmProvider(self.0, 0);
        }
    }
}
struct Hash(BCRYPT_HASH_HANDLE);
impl Drop for Hash {
    fn drop(&mut self) {
        unsafe {
            let _ = BCryptDestroyHash(self.0);
        }
    }
}
fn sha_reader(mut bytes: impl Read, max: u64) -> R<(String, u64)> {
    let mut alg = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_SHA256_ALGORITHM,
            PCWSTR::null(),
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .ok()?
    }
    let alg = Algorithm(alg);
    let mut h = BCRYPT_HASH_HANDLE::default();
    unsafe { BCryptCreateHash(alg.0, &mut h, None, None, 0).ok()? }
    let h = Hash(h);
    let mut count = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = bytes.read(&mut buf)?;
        if n == 0 {
            break;
        }
        count = count
            .checked_add(n as u64)
            .ok_or("prepared input length overflow")?;
        if count > max {
            return Err("prepared input exceeds bound".into());
        }
        unsafe { BCryptHashData(h.0, &buf[..n], 0).ok()? }
    }
    let mut output = [0u8; 32];
    unsafe { BCryptFinishHash(h.0, &mut output, 0).ok()? }
    Ok((output.iter().map(|b| format!("{b:02x}")).collect(), count))
}
fn verify_file(path: &Path, sha: &str, length: Option<u64>, max: u64) -> R<()> {
    let m = check_file(path)?;
    if m.len() > max || length.is_some_and(|v| v != m.len()) {
        return Err("prepared file length mismatch".into());
    }
    let (actual, n) = sha_reader(fs::File::open(path)?, max)?;
    if actual != sha || n != m.len() || check_file(path)?.len() != n {
        return Err("prepared file digest/length mismatch".into());
    }
    Ok(())
}
fn amd64(path: &Path) -> R<()> {
    let mut f = fs::File::open(path)?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos)?;
    if &dos[..2] != b"MZ" {
        return Err("invalid runtime PE".into());
    }
    let at = u32::from_le_bytes(dos[60..64].try_into()?);
    if !(64..=1_000_000).contains(&at) {
        return Err("invalid runtime PE offset".into());
    }
    f.seek(SeekFrom::Start(u64::from(at)))?;
    let mut pe = [0u8; 6];
    f.read_exact(&mut pe)?;
    if &pe[..4] != b"PE\0\0" || u16::from_le_bytes(pe[4..].try_into()?) != 0x8664 {
        return Err("runtime image is not AMD64".into());
    }
    Ok(())
}
fn tree(dir: &Path, root: &Path, depth: u8, entries: &mut Vec<(String, u64)>) -> R<()> {
    if depth > 16 || entries.len() > 10_000 {
        return Err("prepared directory bound exceeded".into());
    }
    let mut nonempty = false;
    let mut count = 0;
    for e in fs::read_dir(dir)? {
        count += 1;
        if count > 10_000 {
            return Err("prepared directory bound exceeded".into());
        }
        let p = e?.path();
        let meta = plain_metadata(&p)?;
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| safe_part(n))
            .ok_or("unsafe prepared member name")?;
        let _ = name;
        if meta.is_dir() {
            tree(&p, root, depth + 1, entries)?;
            nonempty = true
        } else if meta.is_file() {
            if entries.len() >= 10_000 {
                return Err("prepared member bound exceeded".into());
            }
            let rel = p
                .strip_prefix(root)?
                .to_str()
                .ok_or("invalid prepared path")?
                .replace('\\', "/");
            entries.push((rel, meta.len()));
            nonempty = true;
        } else {
            return Err("nonregular prepared member".into());
        }
    }
    if !nonempty {
        return Err("empty unmanifested directory".into());
    }
    Ok(())
}
pub(crate) struct Prepared {
    root: PathBuf,
    runtime: PathBuf,
    image: PathBuf,
    version: String,
    cab_sha: String,
    manifest_sha: String,
    exe_sha: String,
}
impl Prepared {
    pub(crate) fn admit(
        root: &str,
        version: &str,
        cab_sha: &str,
        manifest_sha: &str,
        exe_sha: &str,
    ) -> R<Self> {
        let temp = env::var("RUNNER_TEMP")?;
        let runtime = format!("{root}\\runtime");
        if !no_override()
            || !lower_hex(exe_sha, 64)
            || !fixed_request(
                hosted(),
                &temp,
                root,
                &runtime,
                version,
                cab_sha,
                manifest_sha,
            )
        {
            return Err(
                "Fixed mode requires dedicated preverified hosted fixture; no fallback".into(),
            );
        }
        let canonical_temp = canonical_plain(Path::new(&temp))?;
        let canonical_root = canonical_plain(Path::new(root))?;
        let canonical_runtime = canonical_plain(Path::new(&runtime))?;
        if canonical_root.parent() != Some(&canonical_temp)
            || canonical_runtime.parent() != Some(&canonical_root)
            || !canonical_runtime.is_dir()
        {
            return Err("canonical runtime is not the exact dedicated child".into());
        }
        let image = canonical_plain(&canonical_runtime.join("msedgewebview2.exe"))?;
        if image.parent() != Some(&canonical_runtime) {
            return Err("unexpected runtime image path".into());
        }
        let prepared = Self {
            root: canonical_root,
            runtime: canonical_runtime,
            image,
            version: version.into(),
            cab_sha: cab_sha.into(),
            manifest_sha: manifest_sha.into(),
            exe_sha: exe_sha.into(),
        };
        prepared.verify()?;
        Ok(prepared)
    }
    pub(crate) fn runtime(&self) -> &Path {
        &self.runtime
    }
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
    pub(crate) fn image(&self) -> &Path {
        &self.image
    }
    pub(crate) fn verify(&self) -> R<()> {
        if !hosted() || !no_override() {
            return Err("Fixed host admission changed".into());
        }
        let temp = env::var("RUNNER_TEMP")?;
        if !fixed_request(
            hosted(),
            &temp,
            self.root.to_str().ok_or("invalid root")?,
            self.runtime.to_str().ok_or("invalid runtime")?,
            &self.version,
            &self.cab_sha,
            &self.manifest_sha,
        ) || canonical_plain(&self.runtime)? != self.runtime
            || canonical_plain(&self.image)? != self.image
        {
            return Err("Fixed fixture path identity changed".into());
        }
        let cab = self.root.join("payload.cab");
        let manifest = self.root.join("runtime.manifest");
        let m = check_file(&manifest)?;
        if m.len() > 4 * 1024 * 1024 {
            return Err("manifest exceeds bound".into());
        }
        let text = fs::read(&manifest)?;
        if text.len() as u64 != m.len()
            || sha_reader(text.as_slice(), 4 * 1024 * 1024)?.0 != self.manifest_sha
        {
            return Err("unapproved prepared manifest".into());
        }
        let expected = parse_manifest(std::str::from_utf8(&text)?, &self.version, &self.cab_sha)
            .ok_or("invalid prepared manifest")?;
        if !expected
            .iter()
            .any(|e| e.path == "msedgewebview2.exe" && e.sha == self.exe_sha)
        {
            return Err("primary image hash not bound to approved manifest".into());
        }
        // Caller supplies an externally reviewed manifest from this exact CAB.
        verify_file(&cab, &self.cab_sha, None, 2 * 1024 * 1024 * 1024)?;
        let mut actual = Vec::new();
        tree(&self.runtime, &self.runtime, 0, &mut actual)?;
        actual.sort_by_key(|e| e.0.to_ascii_lowercase());
        if actual.len() != expected.len()
            || actual
                .iter()
                .zip(&expected)
                .any(|((f, n), e)| f != &e.path || *n != e.length)
        {
            return Err("prepared tree manifest differs".into());
        }
        for e in &expected {
            verify_file(
                &self.runtime.join(e.path.replace('/', "\\")),
                &e.sha,
                Some(e.length),
                4 * 1024 * 1024 * 1024,
            )?;
        }
        amd64(&self.image)?;
        // Use only the actual system PowerShell. Constant script, paths passed as
        // per-child environment values, never interpolated as executable code.
        let ps = literust_browser::security::windows_system_binary(
            r"WindowsPowerShell\v1.0\powershell.exe",
        )?;
        let code = STANDARD.encode(
            TRUST_CHECK
                .encode_utf16()
                .flat_map(|u| u.to_le_bytes())
                .collect::<Vec<_>>(),
        );
        let mut child = Command::new(ps)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-EncodedCommand",
                &code,
            ])
            .env("LITERUST_FIXED_FIXTURE_CAB", &cab)
            .env("LITERUST_FIXED_FIXTURE_IMAGE", &self.image)
            .env("LITERUST_FIXED_FIXTURE_RUNTIME", &self.runtime)
            .env("LITERUST_FIXED_FIXTURE_VERSION", &self.version)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let end = Instant::now() + Duration::from_secs(40);
        loop {
            if child.try_wait()?.is_some() {
                break;
            }
            if Instant::now() >= end {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Fixed trust check deadline".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let output = child.wait_with_output()?;
        if !output.status.success()
            || std::str::from_utf8(&output.stdout)?.trim() != "fixed-trust-checked"
        {
            return Err("Fixed signature, policy, volume, privilege or ACL gate failed".into());
        }
        Ok(())
    }
}
