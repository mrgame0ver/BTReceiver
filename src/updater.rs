use serde::Deserialize;
use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{PCWSTR, w};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_LATEST_API_URL: &str =
    "https://api.github.com/repos/mrgame0ver/BTReceiver/releases/latest";

pub const WM_UPDATER_EVENT: u32 = WM_APP + 25;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_MACHINE_ARM64: u16 = 0xAA64;

static BUSY: AtomicBool = AtomicBool::new(false);
static PENDING_EVENTS: Mutex<Vec<UpdaterEvent>> = Mutex::new(Vec::new());

#[derive(Debug, Clone)]
pub struct ReleaseCandidate {
    pub version: String,
    pub exe_url: Option<String>,
    pub zip_url: Option<String>,
}

#[derive(Debug, Clone)]
pub enum UpdaterEvent {
    CheckCompleted {
        silent: bool,
        result: Result<Option<ReleaseCandidate>, String>,
    },
    InstallCompleted {
        result: Result<PathBuf, String>,
    },
}

#[derive(Deserialize)]
struct GithubReleaseJson {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAssetJson>,
}

#[derive(Deserialize)]
struct GithubAssetJson {
    name: String,
    browser_download_url: String,
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub fn is_busy() -> bool {
    BUSY.load(Ordering::Acquire)
}

pub fn drain_events() -> Vec<UpdaterEvent> {
    if let Ok(mut guard) = PENDING_EVENTS.lock() {
        std::mem::take(&mut *guard)
    } else {
        Vec::new()
    }
}

fn push_event(hwnd_raw: isize, ev: UpdaterEvent) {
    if let Ok(mut guard) = PENDING_EVENTS.lock() {
        guard.push(ev);
    }
    if hwnd_raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_UPDATER_EVENT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Dọn dẹp file `.exe.old` / `.exe.new` còn sót lại sau khi tự cập nhật.
pub fn cleanup_old_binaries(after_update: bool) {
    let Ok(cur_exe) = std::env::current_exe() else {
        return;
    };
    let old_path = with_appended_ext(&cur_exe, "old");
    let new_path = with_appended_ext(&cur_exe, "new");

    let _ = fs::remove_file(&new_path);

    if !old_path.exists() {
        return;
    }

    let attempts = if after_update { 25 } else { 2 };
    for i in 0..attempts {
        if fs::remove_file(&old_path).is_ok() || !old_path.exists() {
            break;
        }
        if i + 1 < attempts {
            std::thread::sleep(Duration::from_millis(120));
        }
    }
}

pub fn spawn_startup_check(hwnd: HWND) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::Builder::new()
        .name("btreceiver-update-startup".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            if BUSY
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return;
            }
            let res = check_latest_release();
            BUSY.store(false, Ordering::Release);
            push_event(
                hwnd_raw,
                UpdaterEvent::CheckCompleted {
                    silent: true,
                    result: res,
                },
            );
        })
        .ok();
}

pub fn spawn_manual_check(hwnd: HWND) -> bool {
    if BUSY
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return false;
    }
    let hwnd_raw = hwnd.0 as isize;
    if std::thread::Builder::new()
        .name("btreceiver-update-check".into())
        .spawn(move || {
            let res = check_latest_release();
            BUSY.store(false, Ordering::Release);
            push_event(
                hwnd_raw,
                UpdaterEvent::CheckCompleted {
                    silent: false,
                    result: res,
                },
            );
        })
        .is_err()
    {
        BUSY.store(false, Ordering::Release);
        return false;
    }
    true
}

pub fn spawn_download_and_apply(hwnd: HWND, candidate: ReleaseCandidate) -> bool {
    if BUSY
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return false;
    }
    let hwnd_raw = hwnd.0 as isize;
    if std::thread::Builder::new()
        .name("btreceiver-update-apply".into())
        .spawn(move || {
            let res = download_and_replace_current_exe(&candidate);
            BUSY.store(false, Ordering::Release);
            push_event(hwnd_raw, UpdaterEvent::InstallCompleted { result: res });
        })
        .is_err()
    {
        BUSY.store(false, Ordering::Release);
        return false;
    }
    true
}

pub fn check_latest_release() -> Result<Option<ReleaseCandidate>, String> {
    check_latest_release_against(CURRENT_VERSION)
}

fn check_latest_release_against(current_ver: &str) -> Result<Option<ReleaseCandidate>, String> {
    let body = https_get_bytes(
        GITHUB_LATEST_API_URL,
        "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n",
        2 * 1024 * 1024,
    )?;

    let parsed: GithubReleaseJson = serde_json::from_slice(&body)
        .map_err(|e| format!("Invalid GitHub JSON response: {e}"))?;

    if parsed.draft || parsed.prerelease {
        return Ok(None);
    }

    let remote_ver = normalize_version(&parsed.tag_name);
    if !is_version_newer(&remote_ver, current_ver) {
        return Ok(None);
    }

    let (exe_url, zip_url) = pick_matching_assets(&parsed.assets);
    if exe_url.is_none() && zip_url.is_none() {
        return Err("No compatible Windows executable asset found in latest release.".into());
    }

    Ok(Some(ReleaseCandidate {
        version: remote_ver,
        exe_url,
        zip_url,
    }))
}

fn pick_matching_assets(assets: &[GithubAssetJson]) -> (Option<String>, Option<String>) {
    let want_arm64 = cfg!(target_arch = "aarch64");
    let mut exact_arch_exe: Option<String> = None;
    let mut generic_exe: Option<String> = None;
    let mut arch_zip: Option<String> = None;

    for a in assets {
        let lower = a.name.to_ascii_lowercase();
        if want_arm64 {
            if lower.ends_with(".exe") && lower.contains("arm64") {
                exact_arch_exe = Some(a.browser_download_url.clone());
            } else if lower == "btreceiver.exe" {
                generic_exe = Some(a.browser_download_url.clone());
            } else if lower.ends_with(".zip") && lower.contains("arm64") {
                arch_zip = Some(a.browser_download_url.clone());
            }
        } else if lower.ends_with(".exe") && (lower.contains("x64") || lower.contains("amd64")) {
            exact_arch_exe = Some(a.browser_download_url.clone());
        } else if lower == "btreceiver.exe" {
            generic_exe = Some(a.browser_download_url.clone());
        } else if lower.ends_with(".zip") && (lower.contains("x64") || lower.contains("amd64")) {
            arch_zip = Some(a.browser_download_url.clone());
        }
    }

    (exact_arch_exe.or(generic_exe), arch_zip)
}

fn download_and_replace_current_exe(candidate: &ReleaseCandidate) -> Result<PathBuf, String> {
    let cur_exe = std::env::current_exe()
        .map_err(|e| format!("Cannot resolve current executable path: {e}"))?;

    let mut valid_pe_bytes: Option<Vec<u8>> = None;
    let mut last_err = String::new();

    if let Some(ref exe_url) = candidate.exe_url {
        match https_get_bytes(exe_url, "Accept: application/octet-stream\r\n", 32 * 1024 * 1024) {
            Ok(bytes) => match verify_pe_executable(&bytes) {
                Ok(()) => valid_pe_bytes = Some(bytes),
                Err(pe_err) => {
                    last_err = format!("Executable asset validation failed: {pe_err}");
                }
            },
            Err(dl_err) => {
                last_err = dl_err;
            }
        }
    }

    if valid_pe_bytes.is_none() {
        if let Some(ref zip_url) = candidate.zip_url {
            let zip_bytes = https_get_bytes(
                zip_url,
                "Accept: application/octet-stream\r\n",
                32 * 1024 * 1024,
            )?;
            let extracted = extract_exe_from_zip_bytes(&zip_bytes)?;
            verify_pe_executable(&extracted)?;
            valid_pe_bytes = Some(extracted);
        }
    }

    let pe_bytes = valid_pe_bytes.ok_or_else(|| {
        if last_err.is_empty() {
            "Failed to download a valid executable for this CPU architecture.".to_string()
        } else {
            last_err
        }
    })?;

    let new_path = with_appended_ext(&cur_exe, "new");
    let old_path = with_appended_ext(&cur_exe, "old");

    let _ = fs::remove_file(&new_path);
    {
        let mut f = fs::File::create(&new_path)
            .map_err(|e| format!("Cannot write temporary update file ({}): {e}", new_path.display()))?;
        f.write_all(&pe_bytes)
            .map_err(|e| format!("Failed writing update binary: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("Failed flushing update binary to disk: {e}"))?;
    }

    let _ = fs::remove_file(&old_path);
    if let Err(e) = fs::rename(&cur_exe, &old_path) {
        let _ = fs::remove_file(&new_path);
        return Err(format!(
            "Cannot rename running executable (check folder write permissions): {e}"
        ));
    }

    if let Err(e) = fs::rename(&new_path, &cur_exe) {
        // Khôi phục lại bản gốc ngay lập tức nếu bước đổi tên thứ 2 gặp sự cố
        let _ = fs::rename(&old_path, &cur_exe);
        let _ = fs::remove_file(&new_path);
        return Err(format!("Failed activating updated executable: {e}"));
    }

    Ok(cur_exe)
}

fn extract_exe_from_zip_bytes(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    if zip_bytes.len() < 64 || &zip_bytes[0..2] != b"PK" {
        return Err("Downloaded archive is not a valid ZIP package.".into());
    }

    let stage_dir = std::env::temp_dir().join(format!("btreceiver_upd_{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage_dir);
    fs::create_dir_all(&stage_dir)
        .map_err(|e| format!("Cannot create temp extraction folder: {e}"))?;

    let zip_file = stage_dir.join("package.zip");
    if let Err(e) = fs::write(&zip_file, zip_bytes) {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(format!("Cannot save temp ZIP archive: {e}"));
    }

    let status = Command::new("tar.exe")
        .arg("-xf")
        .arg(&zip_file)
        .arg("-C")
        .arg(&stage_dir)
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    let exe_candidate = stage_dir.join("BTReceiver.exe");
    let result = match status {
        Ok(st) if st.success() && exe_candidate.exists() => fs::read(&exe_candidate)
            .map_err(|e| format!("Failed reading extracted BTReceiver.exe: {e}")),
        _ => Err("Failed extracting BTReceiver.exe from release ZIP archive.".into()),
    };

    let _ = fs::remove_dir_all(&stage_dir);
    result
}

pub fn verify_pe_executable(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 64 * 1024 {
        return Err(format!(
            "Binary size too small ({} bytes), possibly corrupted.",
            bytes.len()
        ));
    }
    if &bytes[0..2] != b"MZ" {
        return Err("Missing DOS MZ header.".into());
    }
    let pe_offset = u32::from_le_bytes([bytes[0x3C], bytes[0x3D], bytes[0x3E], bytes[0x3F]]) as usize;
    if pe_offset + 6 >= bytes.len() {
        return Err("Corrupted PE header offset.".into());
    }
    if &bytes[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return Err("Missing PE\\0\\0 signature.".into());
    }
    let machine = u16::from_le_bytes([bytes[pe_offset + 4], bytes[pe_offset + 5]]);
    let expected = if cfg!(target_arch = "aarch64") {
        IMAGE_FILE_MACHINE_ARM64
    } else {
        IMAGE_FILE_MACHINE_AMD64
    };
    if machine != expected {
        return Err(format!(
            "CPU architecture mismatch (got 0x{machine:04X}, expected 0x{expected:04X})."
        ));
    }
    Ok(())
}

fn with_appended_ext(path: &Path, extra_ext: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".");
    os.push(extra_ext);
    PathBuf::from(os)
}

pub fn normalize_version(tag: &str) -> String {
    tag.trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .trim()
        .to_string()
}

pub fn is_version_newer(remote: &str, current: &str) -> bool {
    let parse_parts = |s: &str| -> Vec<u32> {
        normalize_version(s)
            .split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .map(|p| p.parse::<u32>().unwrap_or(0))
            .collect()
    };
    let r = parse_parts(remote);
    let c = parse_parts(current);
    let max_len = r.len().max(c.len());
    for i in 0..max_len {
        let rv = *r.get(i).unwrap_or(&0);
        let cv = *c.get(i).unwrap_or(&0);
        if rv > cv {
            return true;
        }
        if rv < cv {
            return false;
        }
    }
    false
}

fn parse_https_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Only HTTPS update URLs are allowed.".to_string())?;

    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };

    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => {
            let parsed_port = p
                .parse::<u16>()
                .map_err(|_| "Invalid HTTPS port in URL.".to_string())?;
            (h, parsed_port)
        }
        None => (host_port, 443),
    };

    if host.is_empty() {
        return Err("Missing hostname in update URL.".into());
    }

    Ok((host.to_string(), port, path.to_string()))
}

fn to_wide_null(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

fn https_get_bytes(url: &str, extra_headers: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let (host, port, path) = parse_https_url(url)?;
    let agent = to_wide_null(&format!("BTReceiver/{CURRENT_VERSION} (Windows; WinHTTP)"));
    let host_w = to_wide_null(&host);
    let path_w = to_wide_null(&path);
    let headers_w: Vec<u16> = extra_headers.encode_utf16().collect();

    unsafe {
        let h_session = WinHttpHandle(WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if h_session.0.is_null() {
            return Err("Failed to initialize WinHTTP session.".into());
        }

        let _ = WinHttpSetTimeouts(h_session.0, 8_000, 10_000, 10_000, 25_000);

        let h_connect = WinHttpHandle(WinHttpConnect(
            h_session.0,
            PCWSTR(host_w.as_ptr()),
            port,
            0,
        ));
        if h_connect.0.is_null() {
            return Err(format!("Cannot connect to {host}."));
        }

        let h_request = WinHttpHandle(WinHttpOpenRequest(
            h_connect.0,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE.0),
        ));
        if h_request.0.is_null() {
            return Err("Failed to create HTTPS GET request.".into());
        }

        let hdr_slice = if headers_w.is_empty() {
            None
        } else {
            Some(headers_w.as_slice())
        };

        WinHttpSendRequest(h_request.0, hdr_slice, None, 0, 0, 0)
            .map_err(|e| format!("Network request failed ({host}): {e}"))?;

        WinHttpReceiveResponse(h_request.0, std::ptr::null_mut())
            .map_err(|e| format!("Failed receiving response from {host}: {e}"))?;

        let mut status_code: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            h_request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut _ as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("Failed reading HTTP status code: {e}"))?;

        if status_code != 200 {
            if status_code == 403 {
                return Err("GitHub API rate limit exceeded (HTTP 403). Please try again later.".into());
            }
            return Err(format!("GitHub returned HTTP {status_code}."));
        }

        let mut out = Vec::new();
        loop {
            let mut avail: u32 = 0;
            WinHttpQueryDataAvailable(h_request.0, &mut avail)
                .map_err(|e| format!("Error checking download stream: {e}"))?;
            if avail == 0 {
                break;
            }
            let chunk_len = (avail as usize).min(64 * 1024);
            if out.len() + chunk_len > max_bytes {
                return Err("Response exceeded maximum allowed size.".into());
            }
            let start = out.len();
            out.resize(start + chunk_len, 0u8);
            let mut read_now: u32 = 0;
            WinHttpReadData(
                h_request.0,
                out[start..].as_mut_ptr() as *mut c_void,
                chunk_len as u32,
                &mut read_now,
            )
            .map_err(|e| format!("Error reading download data: {e}"))?;
            out.truncate(start + read_now as usize);
            if read_now == 0 {
                break;
            }
        }

        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_works() {
        assert!(is_version_newer("v1.2.0", "1.1.1"));
        assert!(is_version_newer("1.1.2", "1.1.1"));
        assert!(is_version_newer("1.10.0", "1.9.9"));
        assert!(!is_version_newer("v1.1.1", "1.1.1"));
        assert!(!is_version_newer("1.1.0", "1.1.1"));
    }

    #[test]
    fn pe_header_validation_rejects_invalid_and_wrong_arch() {
        assert!(verify_pe_executable(b"<html>not an exe</html>").is_err());

        let mut fake = vec![0u8; 70 * 1024];
        fake[0] = b'M';
        fake[1] = b'Z';
        fake[0x3C] = 0x80;
        fake[0x80..0x84].copy_from_slice(b"PE\0\0");
        // Ghi kiến trúc ngược lại để đảm bảo hàm từ chối chính xác
        let wrong_machine: u16 = if cfg!(target_arch = "aarch64") {
            IMAGE_FILE_MACHINE_AMD64
        } else {
            IMAGE_FILE_MACHINE_ARM64
        };
        fake[0x84..0x86].copy_from_slice(&wrong_machine.to_le_bytes());
        assert!(verify_pe_executable(&fake).is_err());

        let right_machine: u16 = if cfg!(target_arch = "aarch64") {
            IMAGE_FILE_MACHINE_ARM64
        } else {
            IMAGE_FILE_MACHINE_AMD64
        };
        fake[0x84..0x86].copy_from_slice(&right_machine.to_le_bytes());
        assert!(verify_pe_executable(&fake).is_ok());
    }

    #[test]
    fn live_github_check_and_download_verified_pe() {
        // Giả lập phiên bản hiện tại là 1.0.0 để buộc tìm thấy bản mới trên GitHub
        let cand = check_latest_release_against("1.0.0")
            .expect("WinHTTP GitHub API call failed")
            .expect("Expected newer release than 1.0.0 on GitHub");

        assert!(is_version_newer(&cand.version, "1.0.0"));

        // Kiểm tra tải thực tế và xác thực PE đúng kiến trúc CPU hiện tại (kể cả fallback qua ZIP)
        let mut pe_ok = false;
        if let Some(ref exe_url) = cand.exe_url {
            if let Ok(bytes) = https_get_bytes(exe_url, "Accept: application/octet-stream\r\n", 32 * 1024 * 1024) {
                if verify_pe_executable(&bytes).is_ok() {
                    pe_ok = true;
                }
            }
        }
        if !pe_ok {
            let zip_url = cand.zip_url.expect("Expected fallback zip_url");
            let zip_bytes = https_get_bytes(&zip_url, "Accept: application/octet-stream\r\n", 32 * 1024 * 1024)
                .expect("Failed downloading fallback ZIP");
            let extracted = extract_exe_from_zip_bytes(&zip_bytes)
                .expect("Failed extracting BTReceiver.exe from ZIP");
            verify_pe_executable(&extracted).expect("Extracted PE failed validation");
            pe_ok = true;
        }
        assert!(pe_ok);
    }
}
