use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use windows::{
    Win32::{
        Foundation::NTSTATUS,
        Networking::WinHttp::*,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        Security::Cryptography::{
            BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS,
            BCRYPT_SHA1_ALGORITHM, BCRYPT_SHA256_ALGORITHM, BCryptCloseAlgorithmProvider, BCryptCreateHash,
            BCryptDestroyHash, BCryptFinishHash, BCryptHashData, BCryptOpenAlgorithmProvider,
        },
    },
    core::{PCWSTR, w},
};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const GITHUB_API_HOST: &str = "api.github.com";
const GITHUB_LATEST_PATH: &str = "/repos/deadnexus106/lunarethwallpaper/releases/latest";
const INSTALLER_ASSET_NAME: &str = "Lunareth-Setup.exe";
const CHECKSUM_ASSET_NAME: &str = "SHA256SUMS.txt";
const MIN_INSTALLER_BYTES: u64 = 1_000_000;
const MAX_INSTALLER_BYTES: u64 = 100 * 1024 * 1024;
const MAX_API_BYTES: usize = 512 * 1024;
const MAX_REDIRECTS: usize = 5;
const TRUSTED_HOSTS: [&str; 4] = [
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let clean = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        if clean.is_empty() || clean.contains(['-', '+']) {
            return None;
        }
        let mut parts = clean.split('.');
        let major = parts.next()?.parse::<u32>().ok()?;
        let minor = parts.next()?.parse::<u32>().ok()?;
        let patch = parts.next()?.parse::<u32>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub installer_url: String,
    pub installer_size: u64,
    pub expected_sha256: String,
    pub notes: String,
}

#[derive(Debug, Deserialize)]
struct ReleasePayload {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

pub fn updates_dir() -> Result<PathBuf> {
    if let Some(local) = std::env::var_os("LOCALAPPDATA")
        && !local.is_empty()
    {
        return Ok(PathBuf::from(local).join("Lunareth").join("updates"));
    }
    Ok(crate::config_dir()?.join("updates"))
}

pub fn is_installed_copy() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    dir.join("unins000.exe").is_file()
}

pub fn is_trusted_github_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host_port = rest.split('/').next().unwrap_or("");
    let host = host_port.strip_suffix(":443").unwrap_or(host_port);
    if host.is_empty() || host.contains('@') {
        return false;
    }
    TRUSTED_HOSTS
        .iter()
        .any(|allowed| host.eq_ignore_ascii_case(allowed))
}

fn split_https_url(url: &str) -> Result<(String, u16, String)> {
    let rest = url
        .strip_prefix("https://")
        .context("Update URL must use HTTPS")?;
    let (host_port, path_part) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().context("Invalid port")?),
        None => (host_port.to_string(), 443),
    };
    Ok((host, port, path_part))
}

pub fn parse_sha256sums(contents: &str, file_name: &str) -> Option<String> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let hash = parts.next()?.trim();
        let name = parts
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('*')
            .trim_start_matches("./");
        if name.eq_ignore_ascii_case(file_name)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn cleanup_old_updates() {
    let Ok(dir) = updates_dir() else {
        return;
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let current = Version::parse(CURRENT_VERSION);
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".part") {
            let _ = fs::remove_file(&path);
            continue;
        }
        if let Some(rest) = name.strip_prefix("Lunareth-Setup-")
            && let Some(ver_str) = rest.strip_suffix(".exe")
            && let (Some(found), Some(cur)) = (Version::parse(ver_str), current)
            && found <= cur
        {
            let _ = fs::remove_file(&path);
        }
    }
}

fn release_asset_url(tag: &str, filename: &str) -> String {
    format!("https://github.com/deadnexus106/lunarethwallpaper/releases/download/{tag}/{filename}")
}

fn validate_release_asset_urls(tag: &str, installer_url: &str, checksum_url: &str) -> Result<()> {
    anyhow::ensure!(
        installer_url == release_asset_url(tag, INSTALLER_ASSET_NAME)
            && checksum_url == release_asset_url(tag, CHECKSUM_ASSET_NAME),
        "Release asset URLs must refer to the same official release tag"
    );
    Ok(())
}

pub fn check_latest() -> Result<Option<UpdateInfo>> {
    let current = Version::parse(CURRENT_VERSION)
        .with_context(|| format!("Invalid current version {CURRENT_VERSION}"))?;
    let api_url = format!("https://{GITHUB_API_HOST}{GITHUB_LATEST_PATH}");
    let body = fetch_bytes(&api_url, MAX_API_BYTES)?;
    let release: ReleasePayload =
        serde_json::from_slice(&body).context("Parse GitHub release response")?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let Some(remote) = Version::parse(&release.tag_name) else {
        return Ok(None);
    };
    if remote <= current {
        return Ok(None);
    }
    let installer = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(INSTALLER_ASSET_NAME))
        .context("Release is missing Lunareth-Setup.exe")?;
    let checksum_asset = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(CHECKSUM_ASSET_NAME))
        .context("Release is missing SHA256SUMS.txt")?;
    if installer.size < MIN_INSTALLER_BYTES || installer.size > MAX_INSTALLER_BYTES {
        bail!("Installer size out of expected bounds: {}", installer.size);
    }
    validate_release_asset_urls(
        &release.tag_name,
        &installer.browser_download_url,
        &checksum_asset.browser_download_url,
    )?;
    let sums_bytes = fetch_bytes(&checksum_asset.browser_download_url, 64 * 1024)?;
    let sums_text = String::from_utf8(sums_bytes).context("SHA256SUMS.txt must be UTF-8")?;
    let expected_sha256 = parse_sha256sums(&sums_text, INSTALLER_ASSET_NAME)
        .context("SHA256SUMS.txt does not contain a valid digest for Lunareth-Setup.exe")?;
    let info = UpdateInfo {
        version: remote.to_string(),
        tag: release.tag_name,
        installer_url: installer.browser_download_url.clone(),
        installer_size: installer.size,
        expected_sha256,
        notes: release.body.unwrap_or_default(),
    };
    validate_update_info(&info)?;
    Ok(Some(info))
}

fn validate_update_info(info: &UpdateInfo) -> Result<()> {
    let current = Version::parse(CURRENT_VERSION).context("Invalid current version")?;
    let version = Version::parse(&info.version).context("Invalid release version")?;
    anyhow::ensure!(version > current && version.to_string() == info.version
        && Version::parse(&info.tag) == Some(version), "Invalid update version");
    anyhow::ensure!(
        info.installer_url == release_asset_url(&info.tag, INSTALLER_ASSET_NAME),
        "Unexpected official installer URL"
    );
    anyhow::ensure!((MIN_INSTALLER_BYTES..=MAX_INSTALLER_BYTES).contains(&info.installer_size)
        && info.expected_sha256.len() == 64 && info.expected_sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid installer metadata");
    Ok(())
}

fn verify_installer(info: &UpdateInfo, path: &Path) -> Result<PathBuf> {
    validate_update_info(info)?;
    let safe = crate::validate_local_file(path, Some(MAX_INSTALLER_BYTES))?;
    anyhow::ensure!(fs::metadata(&safe)?.len() == info.installer_size, "Installer size mismatch");
    let mut header = [0u8; 2];
    File::open(&safe)?.read_exact(&mut header)?;
    anyhow::ensure!(&header == b"MZ", "Invalid Windows installer header");
    anyhow::ensure!(sha256_file_cng(&safe)?.eq_ignore_ascii_case(&info.expected_sha256), "Installer SHA-256 mismatch");
    Ok(safe)
}

fn mark_internet_origin(path: &Path) -> Result<()> {
    let name = path.file_name().and_then(|n| n.to_str()).context("Invalid installer name")?;
    let zone_path = path.with_file_name(format!("{name}:Zone.Identifier"));
    fs::write(&zone_path, "[ZoneTransfer]\r\nZoneId=3\r\n")
        .context("Mark downloaded installer as internet-origin; use the official release page if unsupported")?;
    Ok(())
}

pub fn download_verified_update(info: &UpdateInfo, mut progress: impl FnMut(u64) -> Result<()>) -> Result<PathBuf> {
    validate_update_info(info)?;
    let directory = updates_dir()?;
    fs::create_dir_all(&directory)?;
    let final_path = directory.join(format!("Lunareth-Setup-{}.exe", info.version));
    if let Ok(safe) = verify_installer(info, &final_path) {
        mark_internet_origin(&safe)?;
        progress(info.installer_size)?;
        return Ok(safe);
    }
    let mut temp = tempfile::Builder::new().suffix(".part").tempfile_in(&directory)?;
    let size = stream_https_to_writer(&info.installer_url, temp.as_file_mut(),
        info.installer_size, is_trusted_github_url, "Accept: application/octet-stream\r\n", &mut progress)?;
    anyhow::ensure!(size == info.installer_size, "Incomplete installer download");
    temp.as_file().sync_all()?;
    let safe_temp = verify_installer(info, temp.path())?;
    // Mark the verified temporary file before publishing the executable name.
    // NTFS preserves the alternate stream across a same-directory rename.
    mark_internet_origin(&safe_temp)?;
    temp.persist(&final_path).context("Save verified installer")?;
    let safe = verify_installer(info, &final_path)?;
    mark_internet_origin(&safe)?;
    Ok(safe)
}

/// Called only after the user explicitly chooses to open the verified installer.
/// No unattended flags, elevation or security overrides.
pub fn open_verified_installer(info: &UpdateInfo, path: &Path) -> Result<()> {
    anyhow::ensure!(path.file_name().and_then(|n| n.to_str()) == Some(format!("Lunareth-Setup-{}.exe", info.version).as_str()), "Unexpected installer filename");
    let safe = verify_installer(info, path)?;
    // Reapply internet-origin metadata before opening through the normal shell.
    mark_internet_origin(&safe)?;
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = safe.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: NUL-terminated local path is valid for this synchronous shell call.
    let result = unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(wide.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
    };
    anyhow::ensure!(result.0 as usize > 32, "Windows did not open the installer. Check your security software.");
    Ok(())
}

pub fn sha256_file_cng(path: &Path) -> Result<String> {
    hash_file_cng(path, BCRYPT_SHA256_ALGORITHM, 32)
}

pub(crate) fn sha1_file_cng(path: &Path) -> Result<String> {
    hash_file_cng(path, BCRYPT_SHA1_ALGORITHM, 20)
}

fn hash_file_cng(path: &Path, algorithm: PCWSTR, digest_len: usize) -> Result<String> {
    struct AlgGuard(BCRYPT_ALG_HANDLE);
    impl Drop for AlgGuard {
        fn drop(&mut self) {
            // SAFETY: Handle was opened by BCryptOpenAlgorithmProvider.
            let _ = unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
        }
    }
    struct HashGuard(BCRYPT_HASH_HANDLE);
    impl Drop for HashGuard {
        fn drop(&mut self) {
            // SAFETY: Handle was created by BCryptCreateHash.
            let _ = unsafe { BCryptDestroyHash(self.0) };
        }
    }
    fn check_nt(status: NTSTATUS, op: &str) -> Result<()> {
        if status.0 < 0 {
            bail!("{op} failed (0x{:08X})", status.0 as u32);
        }
        Ok(())
    }

    let mut alg = BCRYPT_ALG_HANDLE::default();
    // SAFETY: Stack pointer receives opened algorithm provider handle.
    let status = unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            algorithm,
            PCWSTR::null(),
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
    };
    check_nt(status, "BCryptOpenAlgorithmProvider")?;
    let _alg_guard = AlgGuard(alg);

    let mut hash = BCRYPT_HASH_HANDLE::default();
    // SAFETY: Stack pointer receives created hash handle; algorithm outlives it.
    let status = unsafe { BCryptCreateHash(alg, &mut hash, None, None, 0) };
    check_nt(status, "BCryptCreateHash")?;
    let _hash_guard = HashGuard(hash);

    let mut file = File::open(path)?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        // SAFETY: `hash` is valid and `buf[..read]` is initialized.
        let status = unsafe { BCryptHashData(hash, &buf[..read], 0) };
        check_nt(status, "BCryptHashData")?;
    }

    let mut digest = vec![0u8; digest_len];
    // SAFETY: The caller supplies the corresponding digest length.
    let status = unsafe { BCryptFinishHash(hash, &mut digest, 0) };
    check_nt(status, "BCryptFinishHash")?;

    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

struct WinHttpHandle(*mut core::ffi::c_void);
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Handle came from WinHttpOpen/Connect/OpenRequest.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn query_status_and_location(
    request: *mut core::ffi::c_void,
) -> Result<(u32, u64, Option<String>)> {
    let mut status_code: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as u32;
    let mut index = 0u32;
    // SAFETY: Queries numeric HTTP status code into stack u32.
    unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut len,
            &mut index,
        )?;
    }

    let mut content_length: u64 = 0;
    let mut cl_buf = [0u16; 32];
    let mut cl_bytes = (cl_buf.len() * 2) as u32;
    let mut cl_idx = 0u32;
    // SAFETY: Optional Content-Length header query into stack buffer.
    if unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH,
            PCWSTR::null(),
            Some(cl_buf.as_mut_ptr().cast()),
            &mut cl_bytes,
            &mut cl_idx,
        )
    }
    .is_ok()
    {
        let chars = (cl_bytes as usize) / 2;
        if let Ok(parsed) = String::from_utf16_lossy(&cl_buf[..chars])
            .trim_matches('\0')
            .trim()
            .parse::<u64>()
        {
            content_length = parsed;
        }
    }

    let mut location = None;
    if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
        let mut loc_buf = [0u16; 2048];
        let mut loc_bytes = (loc_buf.len() * 2) as u32;
        let mut loc_idx = 0u32;
        // SAFETY: Queries Location redirect header into stack UTF-16 buffer.
        if unsafe {
            WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_LOCATION,
                PCWSTR::null(),
                Some(loc_buf.as_mut_ptr().cast()),
                &mut loc_bytes,
                &mut loc_idx,
            )
        }
        .is_ok()
        {
            let chars = (loc_bytes as usize) / 2;
            let text = String::from_utf16_lossy(&loc_buf[..chars])
                .trim_matches('\0')
                .trim()
                .to_string();
            if !text.is_empty() {
                location = Some(text);
            }
        }
    }

    Ok((status_code, content_length, location))
}

fn fetch_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    stream_https_to_writer(url, &mut out, max_bytes as u64, is_trusted_github_url, GITHUB_HEADERS, |_| Ok(()))?;
    if out.len() > max_bytes {
        bail!("Response exceeded {max_bytes} byte limit");
    }
    Ok(out)
}

const GITHUB_HEADERS: &str = "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n";

pub(crate) fn stream_https_to_writer<W: Write>(
    url: &str,
    writer: &mut W,
    max_bytes: u64,
    allowed: impl Fn(&str) -> bool,
    request_headers: &str,
    mut on_progress: impl FnMut(u64) -> Result<()>,
) -> Result<u64> {
    let agent = wide_null(&format!("Lunareth/{CURRENT_VERSION} (https://github.com/deadnexus106/lunarethwallpaper)"));
    // SAFETY: Creates a WinHTTP session with OS proxy auto-detection.
    let session = WinHttpHandle(unsafe {
        WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    });
    if session.0.is_null() {
        bail!("WinHttpOpen failed: {}", windows::core::Error::from_win32());
    }

    // Limit individual DNS, connect, send and receive operations.
    unsafe { WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 20_000)?; }
    let mut current_url = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        anyhow::ensure!(allowed(&current_url), "Untrusted download URL");
        let (host, port, path) = split_https_url(&current_url)?;
        let host_w = wide_null(&host);
        let path_w = wide_null(&path);
        let verb_w = wide_null("GET");
        // SAFETY: Session handle is live; connects to HTTPS host on specified port.
        let connect =
            WinHttpHandle(unsafe { WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), port, 0) });
        if connect.0.is_null() {
            bail!(
                "WinHttpConnect failed: {}",
                windows::core::Error::from_win32()
            );
        }
        // SAFETY: Connect handle is live; opens an HTTPS GET request with TLS validation enabled.
        let request = WinHttpHandle(unsafe {
            WinHttpOpenRequest(
                connect.0,
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        });
        if request.0.is_null() {
            bail!(
                "WinHttpOpenRequest failed: {}",
                windows::core::Error::from_win32()
            );
        }
        // Disable automatic redirects so every redirect hop is validated against TRUSTED_HOSTS.
        let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
        // SAFETY: Request handle is live; sets redirect policy option.
        unsafe {
            WinHttpSetOption(
                Some(request.0),
                WINHTTP_OPTION_REDIRECT_POLICY,
                Some(&never),
            )?;
        }
        let headers = wide_null(request_headers);
        let hdr_slice = &headers[..headers.len().saturating_sub(1)];
        // SAFETY: Request handle and header slice are live for this synchronous send/receive.
        unsafe {
            WinHttpSendRequest(request.0, Some(hdr_slice), None, 0, 0, 0)?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        }

        let (status, content_length, location) = query_status_and_location(request.0)?;
        if let Some(next_url) = location {
            if !allowed(&next_url) {
                bail!("Blocked redirect to untrusted URL: {next_url}");
            }
            current_url = next_url;
            continue;
        }
        if status != 200 {
            bail!("Download server returned HTTP {status}");
        }
        if content_length > max_bytes {
            bail!("Download size ({content_length} bytes) exceeds limit");
        }

        let mut total_read = 0u64;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut bytes_read = 0u32;
            // SAFETY: Request handle is live and buffer is writable up to buf.len().
            unsafe {
                WinHttpReadData(
                    request.0,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut bytes_read,
                )?;
            }
            if bytes_read == 0 {
                break;
            }
            total_read = total_read.saturating_add(u64::from(bytes_read));
            if total_read > max_bytes {
                bail!("Download exceeded {max_bytes} byte limit");
            }
            writer.write_all(&buf[..bytes_read as usize])?;
            on_progress(total_read)?;
        }
        return Ok(total_read);
    }
    bail!("Too many download redirects")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_version_and_compare() {
        let v012 = Version::parse("0.1.2").unwrap();
        let v013 = Version::parse("v0.1.3").unwrap();
        let v100 = Version::parse("V1.0.0").unwrap();
        assert!(v013 > v012);
        assert!(v100 > v013);
        assert_eq!(Version::parse("v0.1.2"), Some(v012));
        assert_eq!(Version::parse("v0.1.3-beta"), None);
        assert_eq!(Version::parse("0.1"), None);
    }

    #[test]
    fn parse_sha256sums_extracts_installer_digest() {
        let body = "8a8435c8cf90cfa7cf94a515a2bceebef31ca1e2087ff5b9764b21ea41dd4112 *Lunareth-Setup.exe\n";
        assert_eq!(
            parse_sha256sums(body, INSTALLER_ASSET_NAME).as_deref(),
            Some("8a8435c8cf90cfa7cf94a515a2bceebef31ca1e2087ff5b9764b21ea41dd4112")
        );
        assert_eq!(
            parse_sha256sums("deadbeef *Lunareth-Setup.exe", INSTALLER_ASSET_NAME),
            None
        );
        assert_eq!(
            parse_sha256sums(
                "8a8435c8cf90cfa7cf94a515a2bceebef31ca1e2087ff5b9764b21ea41dd4112 *Other.exe",
                INSTALLER_ASSET_NAME
            ),
            None
        );
    }

    #[test]
    fn trusted_github_url_checks_https_and_host() {
        assert!(is_trusted_github_url(
            "https://api.github.com/repos/deadnexus106/lunarethwallpaper/releases/latest"
        ));
        assert!(is_trusted_github_url(
            "https://github.com/aamir-dev7/Lunareth/releases/download/v0.1.2/Lunareth-Setup.exe"
        ));
        assert!(is_trusted_github_url(
            "https://objects.githubusercontent.com/some/asset"
        ));
        assert!(!is_trusted_github_url(
            "http://github.com/aamir-dev7/Lunareth"
        ));
        assert!(!is_trusted_github_url(
            "https://evil.com/Lunareth-Setup.exe"
        ));
        assert!(!is_trusted_github_url(
            "https://github.com@evil.com/Lunareth-Setup.exe"
        ));
        assert!(!is_trusted_github_url("https://github.com:8443/file"));
        assert!(!is_trusted_github_url("https://github.com:443@evil.com/file"));
    }

    #[test]
    fn sha256_file_cng_matches_known_vector() {
        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        tmp.write_all(b"abc").unwrap();
        tmp.flush().unwrap();
        let digest = sha256_file_cng(tmp.path()).unwrap();
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn sha1_file_cng_matches_known_vector() {
        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        tmp.write_all(b"abc").unwrap();
        tmp.flush().unwrap();
        assert_eq!(sha1_file_cng(tmp.path()).unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn update_download_requires_exact_release_url() {
        let mut info = UpdateInfo {
            version: "999.0.0".into(), tag: "v999.0.0".into(),
            installer_url: "https://github.com/deadnexus106/lunarethwallpaper/releases/download/v999.0.0/Lunareth-Setup.exe".into(),
            installer_size: 5_000_000, expected_sha256: "a".repeat(64), notes: String::new(),
        };
        assert!(validate_update_info(&info).is_ok());
        info.installer_url = "https://github.com/other/repo/releases/download/v999.0.0/Lunareth-Setup.exe".into();
        assert!(validate_update_info(&info).is_err());
    }

    #[test]
    fn release_checksum_must_match_exact_tag() {
        let tag = "v999.0.0";
        let installer = release_asset_url(tag, INSTALLER_ASSET_NAME);
        let checksum = release_asset_url(tag, CHECKSUM_ASSET_NAME);
        assert!(validate_release_asset_urls(tag, &installer, &checksum).is_ok());
        let stale = release_asset_url("v998.0.0", CHECKSUM_ASSET_NAME);
        assert!(validate_release_asset_urls(tag, &installer, &stale).is_err());
        let wrong_asset = release_asset_url(tag, "other.txt");
        assert!(validate_release_asset_urls(tag, &installer, &wrong_asset).is_err());
    }

    #[test]
    fn internet_origin_survives_same_directory_persist() {
        let dir = tempfile::tempdir().unwrap();
        let mut temporary = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        temporary.write_all(b"test").unwrap();
        temporary.flush().unwrap();
        mark_internet_origin(temporary.path()).unwrap();
        let final_path = dir.path().join("test.exe");
        temporary.persist(&final_path).unwrap();
        assert_eq!(fs::read(&final_path).unwrap(), b"test");
        let zone = final_path.with_file_name("test.exe:Zone.Identifier");
        assert_eq!(fs::read_to_string(zone).unwrap(), "[ZoneTransfer]\r\nZoneId=3\r\n");
    }

    #[test]
    #[ignore = "hits live github.com API over WinHTTP; run manually with --ignored"]
    fn live_github_release_check_succeeds() {
        let result = check_latest().expect("WinHTTP GitHub latest-release check should succeed");
        if let Some(info) = result {
            assert!(!info.version.is_empty());
            assert!(is_trusted_github_url(&info.installer_url));
            assert_eq!(info.expected_sha256.len(), 64);
        }
    }
}
