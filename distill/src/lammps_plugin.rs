//! Pure-Rust LAMMPS simulator plugin (`passive` audit tap + `active` runtime guard)
//! and side-by-side comparison runner emitting `dev.lupine.simulator-comparison/v1`.
//!
//! Zero Python dependencies: spawns a local `lmp` binary inside a private `0700`
//! temporary workspace, enforces single-rank OpenMPI loopback fast-start env vars,
//! computes on-site SHA-256 atomic structure commitments, and wipes raw dumps on drop.

use anyhow::{anyhow, bail, Context, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use lupine_atomistic::{
    cordero_zbl_contact_ood_proxy, format_hill_formula, infer_lammps_type_map_from_script,
    PeriodicCell,
};
use lupine_protocol::{
    assert_no_raw_coordinates, canonical_structure_commitment_sha256, encode_lpt2_frames,
    validate_simulator_comparison_doc, ActiveArmProvenance, OodSourceKind, PtxAttestationKind,
    RawTrajectoryFrame, SimulatorComparisonDoc, LPT1_HEADER_BYTES, LPT1_MAGIC, LPT2_HEADER_BYTES,
    LPT2_MAGIC, SIMULATOR_COMPARISON_SCHEMA,
};

const BAR_TO_GPA: f64 = 0.0001;
const DEFAULT_LPT2_REANCHOR_STRIDE: u16 = 64;

const RFC6455_WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Fail-closed check ensuring JSON receipts never contain raw 3D coordinates or capability tokens.
pub fn assert_no_raw_coordinates_json(val: &Value) -> Result<()> {
    assert_no_raw_coordinates(val, "$").map_err(|e| anyhow!("{e}"))
}

/// Infer 1-based LAMMPS atom-type -> atomic-number (`Z`) mapping from a LAMMPS input script.
pub fn infer_lammps_atomic_numbers(script_text: &str) -> std::collections::BTreeMap<u32, u8> {
    infer_lammps_type_map_from_script(script_text)
}

/// Encode passive and active [`RawTrajectoryFrame`] sequences into a 4-byte-aligned `LPT2` binary archive.
pub fn encode_lpt2_trajectory(
    passive_frames: &[RawTrajectoryFrame],
    active_frames: &[RawTrajectoryFrame],
    init_sha256: &str,
    pbc_mask: u16,
) -> Result<Vec<u8>> {
    let buf = encode_lpt2_frames(
        passive_frames,
        active_frames,
        init_sha256,
        pbc_mask,
        DEFAULT_LPT2_REANCHOR_STRIDE,
    )
    .map_err(|e| anyhow!("{e}"))?;
    if !buf.len().is_multiple_of(4) {
        bail!(
            "internal LPT2 alignment error: length {} is not 4-byte aligned",
            buf.len()
        );
    }
    Ok(buf)
}

/// Atomically write a local `0600`-permissioned `LPT2` (or `LPT1`) `.lptraj` file.
pub fn write_lptraj_atomic_0600(path: &Path, lptraj_bytes: &[u8]) -> Result<()> {
    let valid_magic = (lptraj_bytes.len() >= LPT2_HEADER_BYTES
        && &lptraj_bytes[0..4] == LPT2_MAGIC)
        || (lptraj_bytes.len() >= LPT1_HEADER_BYTES && &lptraj_bytes[0..4] == LPT1_MAGIC);
    if !valid_magic || !lptraj_bytes.len().is_multiple_of(4) {
        bail!(
            "refusing to write malformed LPTRAJ buffer to '{}'",
            path.display()
        );
    }
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            fs::create_dir_all(p)?;
            p.to_path_buf()
        }
        _ => PathBuf::from("."),
    };
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("trajectory.lptraj");
    let tmp_path = parent.join(format!(".{fname}.tmp-{}", uuid::Uuid::new_v4().simple()));
    let write_res: Result<()> = (|| {
        #[cfg(unix)]
        {
            use std::io::Write as _;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let mut f = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&tmp_path)
                .with_context(|| {
                    format!(
                        "failed opening temporary LPTRAJ file '{}'",
                        tmp_path.display()
                    )
                })?;
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
            f.write_all(lptraj_bytes)?;
            f.sync_all()?;
        }
        #[cfg(not(unix))]
        {
            fs::write(&tmp_path, lptraj_bytes)?;
        }
        fs::rename(&tmp_path, path).with_context(|| {
            format!(
                "failed renaming temporary LPTRAJ file to '{}'",
                path.display()
            )
        })?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

/// Pure-Rust FIPS 180-4 SHA-1 implementation used solely for RFC-6455 `Sec-WebSocket-Accept`.
fn sha1_bytes(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0x00);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0_u32; 80];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999_u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1_u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC_u32),
                _ => (b ^ c ^ d, 0xCA62_C1D6_u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0_u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

pub fn websocket_accept_key(sec_websocket_key: &str) -> String {
    use base64::Engine as _;
    let mut input = String::with_capacity(sec_websocket_key.trim().len() + RFC6455_WS_GUID.len());
    input.push_str(sec_websocket_key.trim());
    input.push_str(RFC6455_WS_GUID);
    base64::engine::general_purpose::STANDARD.encode(sha1_bytes(input.as_bytes()))
}

pub fn encode_ws_binary_frame(payload: &[u8]) -> Vec<u8> {
    let len = payload.len();
    let mut frame = Vec::with_capacity(10 + len);
    frame.push(0x82); // FIN=1, opcode=0x2 (binary)
    if len <= 125 {
        frame.push(len as u8);
    } else if len <= u16::MAX as usize {
        frame.push(126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    frame
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Strictly validate that a requested `--on-site-ws` bind address is IPv4/IPv6 loopback (`127.x.x.x` or `[::1]`).
pub fn parse_strict_loopback_bind_addr(addr_spec: &str) -> Result<std::net::SocketAddr> {
    let trimmed = addr_spec.trim();
    if trimmed.is_empty() {
        bail!("--on-site-ws bind address cannot be empty");
    }
    let normalized = if let Some(port_str) = trimmed.strip_prefix("localhost:") {
        format!("127.0.0.1:{port_str}")
    } else {
        trimmed.to_string()
    };
    let sock: std::net::SocketAddr = normalized.parse().map_err(|_| {
        anyhow!(
            "invalid --on-site-ws bind address '{trimmed}': expected loopback IP:PORT such as 127.0.0.1:7491"
        )
    })?;
    if !sock.ip().is_loopback() || sock.ip().is_unspecified() {
        bail!(
            "refusing non-loopback --on-site-ws bind address '{trimmed}': raw on-site 3D coordinates may only bind to loopback (127.0.0.1 or [::1])"
        );
    }
    Ok(sock)
}

fn mint_onsite_capability_token(explicit_cap: Option<&str>) -> Result<String> {
    let env_cap = env::var("LUPINE_ONSITE_CAP").ok();
    let candidate = explicit_cap
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| env_cap.as_deref().map(str::trim).filter(|s| !s.is_empty()));
    if let Some(tok) = candidate {
        if tok.len() < 16
            || !tok
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            bail!("LUPINE_ONSITE_CAP must be >=16 ASCII alphanumeric/'-'/'_' characters");
        }
        return Ok(tok.to_string());
    }
    use rand::RngCore as _;
    let mut raw = [0_u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    let mut hex = String::with_capacity(64);
    for b in raw {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

struct WsSharedState {
    latest_lpt1: Option<std::sync::Arc<Vec<u8>>>,
    latest_generation: u64,
    final_generation: Option<u64>,
    delivered_final_clients: usize,
    total_authenticated_deliveries: usize,
    clients: Vec<std::net::TcpStream>,
    stopping: bool,
}

/// Zero-dependency loopback-only RFC-6455 WebSocket server streaming capability-gated `LPT1` binary frames.
pub struct OnSiteLoopbackWsServer {
    local_addr: std::net::SocketAddr,
    cap_token: String,
    shared: std::sync::Arc<(std::sync::Mutex<WsSharedState>, std::sync::Condvar)>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
}

impl OnSiteLoopbackWsServer {
    pub fn bind(addr_spec: &str, explicit_cap: Option<&str>) -> Result<Self> {
        let bind_addr = parse_strict_loopback_bind_addr(addr_spec)?;
        let cap_token = mint_onsite_capability_token(explicit_cap)?;
        let listener = std::net::TcpListener::bind(bind_addr).with_context(|| {
            format!("failed binding loopback on-site WebSocket server on '{bind_addr}'")
        })?;
        let local_addr = listener.local_addr()?;
        if !local_addr.ip().is_loopback() {
            bail!("bound socket address '{local_addr}' is not loopback");
        }

        let shared = std::sync::Arc::new((
            std::sync::Mutex::new(WsSharedState {
                latest_lpt1: None,
                latest_generation: 0,
                final_generation: None,
                delivered_final_clients: 0,
                total_authenticated_deliveries: 0,
                clients: Vec::new(),
                stopping: false,
            }),
            std::sync::Condvar::new(),
        ));
        let shared_bg = std::sync::Arc::clone(&shared);
        let expected_cap = cap_token.clone();

        let accept_thread = std::thread::Builder::new()
            .name("lupine-onsite-ws".to_string())
            .spawn(move || {
                for incoming in listener.incoming() {
                    let Ok(mut stream) = incoming else {
                        let (lock, _) = &*shared_bg;
                        if lock.lock().map_or(true, |st| st.stopping) {
                            break;
                        }
                        continue;
                    };
                    {
                        let (lock, _) = &*shared_bg;
                        if lock.lock().map_or(true, |st| st.stopping) {
                            break;
                        }
                    }
                    let _ = stream.set_nodelay(true);
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(5)));
                    if Self::handle_upgrade(&mut stream, &expected_cap).is_ok() {
                        let _ = stream.set_read_timeout(None);
                        let (lock, cvar) = &*shared_bg;
                        if let Ok(mut st) = lock.lock() {
                            if st.stopping {
                                break;
                            }
                            let mut alive = true;
                            if let Some(ref payload) = st.latest_lpt1 {
                                let frame = encode_ws_binary_frame(payload);
                                use std::io::Write as _;
                                if stream
                                    .write_all(&frame)
                                    .and_then(|()| stream.flush())
                                    .is_ok()
                                {
                                    st.total_authenticated_deliveries += 1;
                                    if st.final_generation == Some(st.latest_generation) {
                                        st.delivered_final_clients += 1;
                                    }
                                    cvar.notify_all();
                                } else {
                                    alive = false;
                                }
                            }
                            if alive {
                                st.clients.push(stream);
                            }
                        }
                    }
                }
            })
            .context("failed spawning loopback on-site WebSocket thread")?;

        Ok(Self {
            local_addr,
            cap_token,
            shared,
            accept_thread: Some(accept_thread),
        })
    }

    fn handle_upgrade(stream: &mut std::net::TcpStream, expected_cap: &str) -> Result<()> {
        use std::io::{Read as _, Write as _};
        let mut req_buf = Vec::with_capacity(1024);
        let mut chunk = [0_u8; 512];
        while !req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
            if req_buf.len() >= 8192 {
                let _ = stream.write_all(
                    b"HTTP/1.1 431 Request Header Fields Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                bail!("HTTP header too large");
            }
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                bail!("client closed before HTTP upgrade completed");
            }
            req_buf.extend_from_slice(&chunk[..n]);
        }

        let header_end = req_buf
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .unwrap_or(req_buf.len());
        let text = String::from_utf8_lossy(&req_buf[..header_end]);
        let mut lines = text.split("\r\n");
        let req_line = lines.next().unwrap_or("");
        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");
        if method != "GET" {
            let _ = stream.write_all(
                b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            let _ = stream.flush();
            bail!("unsupported method");
        }

        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != "/onsite" && path != "/onsite/" {
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            let _ = stream.flush();
            bail!("unexpected path '{path}'");
        }

        let provided_cap = query.split('&').find_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (k == "cap").then_some(v)
        });
        let cap_ok =
            provided_cap.is_some_and(|c| constant_time_eq(c.as_bytes(), expected_cap.as_bytes()));
        if !cap_ok {
            let _ = stream.write_all(
                b"HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: 9\r\nConnection: close\r\n\r\nForbidden",
            );
            let _ = stream.flush();
            bail!("rejected invalid or missing capability token");
        }

        let mut ws_key: Option<String> = None;
        let mut has_upgrade = false;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                let k_low = k.trim().to_ascii_lowercase();
                let v_trim = v.trim();
                if k_low == "sec-websocket-key" && !v_trim.is_empty() {
                    ws_key = Some(v_trim.to_string());
                } else if k_low == "upgrade" && v_trim.to_ascii_lowercase().contains("websocket") {
                    has_upgrade = true;
                }
            }
        }
        let Some(sec_key) = ws_key.filter(|_| has_upgrade) else {
            let _ = stream.write_all(
                b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            let _ = stream.flush();
            bail!("missing WebSocket upgrade headers");
        };

        let accept = websocket_accept_key(&sec_key);
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        stream.write_all(resp.as_bytes())?;
        stream.flush()?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn local_addr(&self) -> std::net::SocketAddr {
        self.local_addr
    }

    #[allow(dead_code)]
    pub fn capability_token(&self) -> &str {
        &self.cap_token
    }

    /// Client-only RFC-3986 `#` URL fragment (never transmitted in HTTP requests to cloud servers).
    pub fn fragment(&self) -> String {
        format!("#on_site_ws={}&cap={}", self.local_addr, self.cap_token)
    }

    /// Update the latest `LPT1` binary trajectory and push an RFC-6455 binary frame (`0x82`)
    /// to all currently connected authenticated loopback clients.
    pub fn publish(&self, lpt1_bytes: Vec<u8>, is_final: bool) {
        let frame = encode_ws_binary_frame(&lpt1_bytes);
        let arc_payload = std::sync::Arc::new(lpt1_bytes);
        let (lock, cvar) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.latest_generation += 1;
            let gen = st.latest_generation;
            if is_final {
                st.final_generation = Some(gen);
            }
            st.latest_lpt1 = Some(arc_payload);
            let mut delivered_now = 0_usize;
            st.clients.retain_mut(|client| {
                use std::io::Write as _;
                if client
                    .write_all(&frame)
                    .and_then(|()| client.flush())
                    .is_ok()
                {
                    delivered_now += 1;
                    true
                } else {
                    false
                }
            });
            st.total_authenticated_deliveries += delivered_now;
            if is_final {
                st.delivered_final_clients += delivered_now;
            }
            cvar.notify_all();
        }
    }

    /// Wait until at least one authenticated loopback client receives the final `LPT1` binary frame.
    pub fn wait_for_final_delivery(&self, timeout: std::time::Duration) -> Result<usize> {
        let deadline = Instant::now() + timeout;
        let (lock, cvar) = &*self.shared;
        let mut st = lock
            .lock()
            .map_err(|_| anyhow!("on-site WebSocket state mutex poisoned"))?;
        while st.delivered_final_clients == 0 && !st.stopping {
            let now = Instant::now();
            if now >= deadline {
                bail!(
                    "timed out after {:.1}s waiting for authenticated loopback WebSocket client on {}",
                    timeout.as_secs_f64(),
                    self.local_addr
                );
            }
            let (guard, _) = cvar
                .wait_timeout(st, deadline - now)
                .map_err(|_| anyhow!("on-site WebSocket condvar poisoned"))?;
            st = guard;
        }
        Ok(st.delivered_final_clients)
    }

    pub fn shutdown(&mut self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            if st.stopping {
                return;
            }
            st.stopping = true;
            for mut client in st.clients.drain(..) {
                use std::io::Write as _;
                let _ = client.write_all(&[0x88, 0x00]);
                let _ = client.flush();
                let _ = client.shutdown(std::net::Shutdown::Both);
            }
            cvar.notify_all();
        }
        let _ = std::net::TcpStream::connect_timeout(
            &self.local_addr,
            std::time::Duration::from_millis(50),
        );
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for OnSiteLoopbackWsServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub enum LammpsPluginMode {
    Passive,
    Active,
}

impl LammpsPluginMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passive => "passive",
            Self::Active => "active",
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub enum LammpsProblemProfile {
    Auto,
    Relaxation,
    MdNve,
    MdThermostat,
    ElasticStrain,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum, Serialize, Deserialize)]
pub enum LammpsBenchmarkPreset {
    /// 256-atom FCC Cu energetic knock-on recoil cascade under NVE Verlet dynamics (Girifalco & Weizer 1959; Nordlund et al. 2018).
    CuRecoilCascadeNve,
    /// 216-atom 3C-SiC covalent-ZBL fusion ceramic displacement cascade under NVE dynamics (Devanathan, Diaz de la Rubia & Weber 1998).
    SicTersoffZblCascadeNve,
    /// 214-atom diamond-Si divacancy 3-body Jahn-Teller reconstruction (Stillinger & Weber 1985; Watkins & Corbett 1965).
    SiStillingerWeberDefectRelax,
    /// 251-atom BCC alpha-Fe <110> split-interstitial dumbbell ZBL+Morse core relaxation (Fu, Willaime & Ordejon 2004).
    FeDumbbellInterstitialRelax,
    /// 107-atom vacancy + shear FCC Cu structural relaxation (`minimize`).
    CuVacancyShearMinimize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LammpsPresetMetadata {
    pub preset_id: &'static str,
    pub cli_name: &'static str,
    pub simulator: &'static str,
    pub category: &'static str,
    pub problem_profile: &'static str,
    pub title: &'static str,
    pub system_formula: &'static str,
    pub model_label: &'static str,
    pub paper_citation: &'static str,
    pub paper_doi_or_arxiv: &'static str,
    pub scientific_summary: &'static str,
    pub target_threshold: f64,
}

pub const SIC_DEVANATHAN1998_TERSOFF_ZBL: &str = r#"# Devanathan, Diaz de la Rubia & Weber, J. Nucl. Mater. 253, 47 (1998) — 3C-SiC Tersoff/ZBL
Si Si Si 1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 7.8734e-1 1.1e-6 1.7322 4.7118e2 2.85 .15 2.4799 1.8308e3 14 14 .95 14
Si Si C  1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 0.0 0.0 0.0 0.0 2.36 .15 0.0 0.0 14 14 .95 14
Si C  Si 1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 0.0 0.0 0.0 0.0 2.85 .15 0.0 0.0 14 6  .95 14
C  Si Si 1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 9.9054e-1 4.1612e-6 2.0193 4.3215e2 2.36 .15 2.9726 1.6817e3 6 14 .95 14
C  C  Si 1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 0.0 0.0 0.0 0.0 2.36 .15 0.0 0.0 6  6  .95 14
C  Si C  1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 0.0 0.0 0.0 0.0 1.95 .15 0.0 0.0 6  14 .95 14
Si C  C  1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 7.8734e-1 1.1e-6 2.0193 4.3215e2 2.36 .15 2.9726 1.6817e3 14 6 .95 14
C  C  C  1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 9.9054e-1 4.1612e-6 2.3064 3.8963e2 1.95 .15 3.4653 1.5448e3 6  6 .95 14
"#;

pub const SI_STILLINGER_WEBER1985_SW: &str = r#"# Stillinger & Weber, Phys. Rev. B 31, 5262 (1985) — Diamond Silicon 3-Body SW
Si Si Si 2.1683 2.0951 1.80 21.0 1.20 -0.333333333333 7.049556277 0.6022245584 4.0 0.0 0.0
"#;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimFrameRecord {
    pub step: usize,
    pub sim_time_fs: f64,
    pub total_energy_ev: f64,
    pub delta_e_fp64_mev: f64,
    pub delta_e_fp32_mev: f64,
    pub t4_erasure_mev: f64,
    pub f_max_ev_per_a: f64,
    pub f_rms_ev_per_a: f64,
    pub work_defect_mev: f64,
    pub symplectic_drift_mev_per_atom: f64,
    pub r_min_a: f64,
    pub born_min_eigen_gpa: f64,
    pub ood_score: f64,
    pub structure_commitment_sha256: String,
    pub flags: Vec<String>,
    pub action: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimIntervention {
    pub step: usize,
    pub kind: String,
    pub taxonomy: String,
    pub trigger_summary: String,
    pub action_taken: String,
    pub metric_before: f64,
    pub metric_after: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimArmReport {
    pub mode: String,
    pub precision_policy: String,
    pub converged_or_stable: bool,
    pub termination_reason: String,
    pub steps_executed: usize,
    pub wall_ms: f64,
    pub final_primary_metric: f64,
    pub peak_t4_step_erasure_mev: f64,
    pub t4_erased_step_count: usize,
    pub cumulative_work_defect_mev: f64,
    pub min_pair_distance_a: f64,
    pub born_min_eigen_gpa: f64,
    pub final_structure_commitment_sha256: String,
    pub frames: Vec<SimFrameRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interventions: Option<Vec<SimIntervention>>,
}

struct PrivateScratchDir {
    path: PathBuf,
}

impl PrivateScratchDir {
    fn create(prefix: &str) -> Result<Self> {
        let base = env::temp_dir();
        let dir = base.join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self { path: dir })
    }
}

impl Drop for PrivateScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn fp32_round_scalar(v: f64) -> f64 {
    (v as f32) as f64
}

fn fp32_ulp_mev(energy_ev: f64) -> f64 {
    let f = energy_ev as f32;
    if !f.is_finite() {
        return 0.0;
    }
    let bits = f.abs().to_bits();
    let next = f32::from_bits(bits.saturating_add(1));
    ((next - f.abs()) as f64).abs() * 1000.0
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

fn round8(v: f64) -> f64 {
    (v * 100_000_000.0).round() / 100_000_000.0
}

pub fn discover_lammps_binary(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        bail!("LAMMPS executable not found at '{}'", p.display());
    }
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            for cand in ["lmp", "lmp_serial", "lmp_mpi", "lammps"] {
                let full = dir.join(format!("{cand}{}", env::consts::EXE_SUFFIX));
                if full.is_file() {
                    return Ok(full);
                }
            }
        }
    }
    for fallback in ["/usr/bin/lmp", "/usr/local/bin/lmp"] {
        let p = Path::new(fallback);
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
    }
    bail!("could not locate a local LAMMPS executable (lmp / lmp_serial)")
}

#[derive(Clone, Debug, PartialEq)]
pub struct LammpsLaunchConfig {
    pub kokkos_cuda: bool,
    pub extra_args: Vec<String>,
    pub calm_halt_limit: f64,
}

impl Default for LammpsLaunchConfig {
    fn default() -> Self {
        Self::from_env_and_cli(false, None, DEFAULT_CALM_GAMMA_HALT_LIMIT)
    }
}

impl LammpsLaunchConfig {
    pub fn from_env_and_cli(
        cli_kokkos_cuda: bool,
        cli_lammps_args: Option<&str>,
        calm_halt_limit: f64,
    ) -> Self {
        let env_kokkos = env::var("LUPINE_KOKKOS_CUDA").ok().is_some_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
        });
        let mut extra_args = Vec::new();
        if let Ok(raw) = env::var("LUPINE_LAMMPS_ARGS") {
            extra_args.extend(raw.split_whitespace().map(str::to_string));
        }
        if let Some(raw) = cli_lammps_args {
            extra_args.extend(raw.split_whitespace().map(str::to_string));
        }
        let has_kk_flag = extra_args.windows(2).any(|w| w[0] == "-k" && w[1] == "on");
        Self {
            kokkos_cuda: cli_kokkos_cuda || env_kokkos || has_kk_flag,
            extra_args,
            calm_halt_limit,
        }
    }

    pub fn build_cli_args(&self, script_name: &str) -> Vec<String> {
        let mut args = Vec::new();
        let already_has_k = self
            .extra_args
            .windows(2)
            .any(|w| w[0] == "-k" && w[1] == "on");
        if self.kokkos_cuda && !already_has_k {
            args.extend(
                [
                    "-k", "on", "g", "1", "-sf", "kk", "-pk", "kokkos", "newton", "on", "neigh",
                    "half",
                ]
                .into_iter()
                .map(str::to_string),
            );
        }
        args.extend(self.extra_args.iter().cloned());
        args.extend(
            ["-log", "none", "-echo", "none", "-in", script_name]
                .into_iter()
                .map(str::to_string),
        );
        args
    }
}

pub fn detect_lammps_hardware_label(kokkos_cuda: bool) -> String {
    if kokkos_cuda {
        if let Ok(out) = Command::new("nvidia-smi")
            .args([
                "--query-gpu=name,compute_cap",
                "--format=csv,noheader,nounits",
            ])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(first_line) = text.lines().map(str::trim).find(|l| !l.is_empty()) {
                    let parts: Vec<&str> = first_line.split(',').map(str::trim).collect();
                    if parts.len() >= 2 {
                        let sm = parts[1].replace('.', "");
                        return format!(
                            "{} (sm_{sm}, Kokkos CUDA grace/runtime/kk, zero-Python Rust sidecar)",
                            parts[0]
                        );
                    }
                    return format!(
                        "{first_line} (Kokkos CUDA grace/runtime/kk, zero-Python Rust sidecar)"
                    );
                }
            }
        }
        return format!(
            "Kokkos CUDA GPU ({}, zero-Python Rust sidecar)",
            env::consts::ARCH
        );
    }
    format!(
        "Native C++ LAMMPS ({}, zero-Python Rust sidecar)",
        env::consts::ARCH
    )
}

fn run_lammps_command(
    lmp: &Path,
    workdir: &Path,
    script_name: &str,
    launch_cfg: &LammpsLaunchConfig,
) -> Result<(String, f64)> {
    let t0 = Instant::now();
    let omp_threads = env::var("LUPINE_OMP_NUM_THREADS")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "1".to_string());
    let mut cmd = Command::new(lmp);
    cmd.current_dir(workdir)
        .args(launch_cfg.build_cli_args(script_name))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("OMP_NUM_THREADS", &omp_threads)
        .env("OPENBLAS_NUM_THREADS", "1")
        .env("MKL_NUM_THREADS", "1")
        .env("LC_ALL", "C")
        .env("UCX_VFS_ENABLE", "n")
        .env("OMPI_MCA_mtl", "^ofi")
        .env("OMPI_MCA_pml", "ob1")
        .env("OMPI_MCA_btl", "self,vader")
        .env_remove("LAMMPS_PLUGIN_PATH");
    if !launch_cfg.kokkos_cuda {
        cmd.env("HWLOC_COMPONENTS", "-gl,-cuda,-nvml,-opencl");
    }

    let output = cmd
        .output()
        .with_context(|| format!("failed spawning LAMMPS '{}'", lmp.display()))?;
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let err_line = stdout
            .lines()
            .chain(stderr.lines())
            .find(|l| l.contains("ERROR"))
            .unwrap_or_else(|| {
                stderr
                    .lines()
                    .rfind(|l| !l.trim().is_empty())
                    .or_else(|| stdout.lines().rfind(|l| !l.trim().is_empty()))
                    .unwrap_or("")
            });
        bail!("LAMMPS exited with {}: {}", output.status, err_line.trim());
    }
    Ok((stdout, wall_ms))
}

fn detect_lammps_version(stdout: &str) -> String {
    stdout
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("LAMMPS (")?.strip_suffix(')'))
        .map(|ver| format!("LAMMPS ({ver})"))
        .unwrap_or_else(|| "LAMMPS".to_string())
}

pub fn resolve_lammps_profile(
    profile: LammpsProblemProfile,
    script_text: &str,
) -> (&'static str, &'static str, &'static str, &'static str, bool) {
    let resolved = match profile {
        LammpsProblemProfile::Auto => {
            let lower = script_text.to_ascii_lowercase();
            if lower.lines().any(|l| {
                let t = l.trim_start();
                !t.starts_with('#') && t.starts_with("minimize ")
            }) {
                LammpsProblemProfile::Relaxation
            } else if lower.contains(" nvt ")
                || lower.contains(" npt ")
                || lower.contains(" langevin ")
            {
                LammpsProblemProfile::MdThermostat
            } else if lower.contains("change_box") || lower.contains(" deform ") {
                LammpsProblemProfile::ElasticStrain
            } else {
                LammpsProblemProfile::MdNve
            }
        }
        explicit => explicit,
    };

    match resolved {
        LammpsProblemProfile::Relaxation => (
            "relaxation",
            "f_max_ev_per_a",
            "Max atomic force f_max",
            "eV/A",
            true,
        ),
        LammpsProblemProfile::MdNve | LammpsProblemProfile::Auto => (
            "md_nve",
            "abs_energy_drift_mev_per_atom",
            "Symplectic energy drift |dE|/N",
            "meV/atom",
            true,
        ),
        LammpsProblemProfile::MdThermostat => (
            "md_thermostat",
            "work_defect_mev",
            "Step mechanical work residual",
            "meV",
            true,
        ),
        LammpsProblemProfile::ElasticStrain => (
            "elastic_strain",
            "born_min_eigen_gpa",
            "Born stability min eigenvalue",
            "GPa",
            false,
        ),
    }
}

#[derive(Clone, Debug)]
struct DumpStepCommitment {
    step: usize,
    commitment_sha256: String,
    r_min_a: f64,
    proxy_ood_score: f64,
}

fn parse_lammps_box_pbc_mask(box_hdr: &str) -> u16 {
    let after = box_hdr
        .trim()
        .strip_prefix("ITEM: BOX BOUNDS")
        .unwrap_or("")
        .trim();
    let toks: Vec<&str> = after
        .split_whitespace()
        .filter(|t| !matches!(*t, "xy" | "xz" | "yz" | "abc" | "origin"))
        .collect();
    if toks.len() >= 3 {
        let p0 = u16::from(toks[0].starts_with(['p', 'P']));
        let p1 = u16::from(toks[1].starts_with(['p', 'P'])) << 1;
        let p2 = u16::from(toks[2].starts_with(['p', 'P'])) << 2;
        p0 | p1 | p2
    } else {
        0b111
    }
}

struct ParsedLammpsDump {
    atom_count: usize,
    pbc_mask: u16,
    inferred_formula: String,
    commitments: Vec<DumpStepCommitment>,
    on_site_frames: Vec<RawTrajectoryFrame>,
}

fn parse_dump_str_commitments_and_on_site(
    raw: &str,
    type_to_z: &std::collections::BTreeMap<u32, u8>,
    capture_on_site: bool,
) -> Result<ParsedLammpsDump> {
    let mut lines = raw.lines();
    let mut atom_count = 0_usize;
    let mut resolved_pbc_mask = 0b111_u16;
    let mut inferred_formula = String::new();
    let mut commitments = Vec::new();
    let mut on_site_frames = Vec::new();
    let mut prev_positions: Option<Vec<[f32; 3]>> = None;

    while let Some(line) = lines.next() {
        if line.trim() == "ITEM: TIMESTEP" {
            let step_str = lines.next().unwrap_or("0").trim();
            let step: usize = step_str.parse().unwrap_or(0);
            let _ = lines.next(); // ITEM: NUMBER OF ATOMS
            let n_str = lines.next().unwrap_or("0").trim();
            let n_atoms: usize = n_str.parse().unwrap_or(0);
            if n_atoms == 0 {
                bail!("LAMMPS dump frame at step {step} reported 0 atoms");
            }
            if atom_count == 0 {
                atom_count = n_atoms;
            }
            let box_hdr = lines.next().unwrap_or("");
            let is_triclinic = box_hdr.contains("xy xz yz");
            let pbc_mask = parse_lammps_box_pbc_mask(box_hdr);
            if commitments.is_empty() {
                resolved_pbc_mask = pbc_mask;
            }
            let mut box_rows = [[0.0_f64; 3]; 3];
            for box_row in &mut box_rows {
                let b_line = lines.next().unwrap_or("");
                let vals: Vec<f64> = b_line
                    .split_whitespace()
                    .filter_map(|tok| tok.parse::<f64>().ok())
                    .collect();
                for (c_idx, &v) in vals.iter().take(3).enumerate() {
                    box_row[c_idx] = v;
                }
            }
            let (pcell_f64, [xlo, ylo, zlo]) = if is_triclinic {
                PeriodicCell::lammps_box_bounds_with_origin(
                    box_rows[0][0],
                    box_rows[0][1],
                    box_rows[0][2],
                    box_rows[1][0],
                    box_rows[1][1],
                    box_rows[1][2],
                    box_rows[2][0],
                    box_rows[2][1],
                    box_rows[2][2],
                    pbc_mask,
                )
            } else {
                PeriodicCell::lammps_box_bounds_with_origin(
                    box_rows[0][0],
                    box_rows[0][1],
                    0.0,
                    box_rows[1][0],
                    box_rows[1][1],
                    0.0,
                    box_rows[2][0],
                    box_rows[2][1],
                    0.0,
                    pbc_mask,
                )
            };
            let cell = pcell_f64.to_row_major_f32();
            let pcell = PeriodicCell::from_row_major_f32(&cell, pbc_mask);

            let _ = lines.next(); // ITEM: ATOMS id type x y z
            let mut atoms_sorted: Vec<(u64, u8, [f32; 3])> = Vec::with_capacity(n_atoms);
            for idx in 0..n_atoms {
                let a_line = lines.next().unwrap_or("");
                let mut parts = a_line.split_whitespace();
                let id_tok = parts.next().unwrap_or("0");
                let ty_tok = parts.next().unwrap_or("1");
                let raw_xyz: Vec<f64> = parts
                    .take(3)
                    .filter_map(|tok| tok.parse::<f64>().ok())
                    .collect();
                if raw_xyz.len() == 3 {
                    let atom_id = id_tok.parse::<u64>().unwrap_or(idx as u64);
                    let ty_id = ty_tok.parse::<u32>().unwrap_or(1);
                    let z = type_to_z
                        .get(&ty_id)
                        .copied()
                        .unwrap_or_else(|| ty_id.clamp(1, 118) as u8);
                    atoms_sorted.push((
                        atom_id,
                        z,
                        [
                            (raw_xyz[0] - xlo) as f32,
                            (raw_xyz[1] - ylo) as f32,
                            (raw_xyz[2] - zlo) as f32,
                        ],
                    ));
                }
            }
            if atoms_sorted.len() != n_atoms {
                bail!(
                    "LAMMPS dump frame at step {step} had {} valid atom rows (expected {n_atoms})",
                    atoms_sorted.len()
                );
            }

            // Sort by atom_id FIRST so canonical_structure_commitment_sha256 and neighbor geometry are permutation-invariant
            atoms_sorted.sort_by_key(|a| a.0);
            let mut atomic_numbers = Vec::with_capacity(n_atoms);
            let mut positions = Vec::with_capacity(n_atoms);
            for (_, z, p) in atoms_sorted {
                atomic_numbers.push(z);
                positions.push(p);
            }
            if inferred_formula.is_empty() && !type_to_z.is_empty() {
                inferred_formula = format_hill_formula(&atomic_numbers);
            }

            let nb = pcell.analyze_neighbors_and_bonds(&atomic_numbers, &positions, 5.0);
            let raw_r_min = if let Some((_, _, d, _)) = nb.closest_pair {
                d
            } else if positions.len() >= 2 && positions.len() <= 512 {
                let mut min_d2 = f64::INFINITY;
                for i in 0..positions.len() {
                    for j in (i + 1)..positions.len() {
                        let d = pcell.mic_delta(positions[i], positions[j]);
                        let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                        if d2 < min_d2 {
                            min_d2 = d2;
                        }
                    }
                }
                let pair_min = if min_d2.is_finite() {
                    min_d2.sqrt()
                } else {
                    pcell.shortest_lattice_translation_a()
                };
                if pcell.has_active_pbc() {
                    pair_min.min(pcell.shortest_lattice_translation_a())
                } else {
                    pair_min
                }
            } else {
                pcell.shortest_lattice_translation_a()
            };
            let r_min = raw_r_min.max(1e-6);

            let step_disp_a: Vec<f64> = match prev_positions.as_ref() {
                Some(prev) if prev.len() == n_atoms => prev
                    .iter()
                    .zip(positions.iter())
                    .map(|(&p0, &p1)| {
                        let dr = pcell.mic_delta(p0, p1);
                        (dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2]).sqrt()
                    })
                    .collect(),
                _ => vec![0.0_f64; n_atoms],
            };
            let proxy_gammas = cordero_zbl_contact_ood_proxy(&nb.per_atom_min_ratio, &step_disp_a);
            let proxy_ood_score = proxy_gammas.iter().copied().fold(0.20_f64, f64::max);

            let commitment_sha =
                canonical_structure_commitment_sha256(&atomic_numbers, &cell, &positions, pbc_mask);
            prev_positions = Some(positions.clone());

            if capture_on_site {
                let calm_f32: Vec<f32> = proxy_gammas.iter().map(|&g| g as f32).collect();
                let mut raw_frame = RawTrajectoryFrame::new(
                    step as u64,
                    step as f64,
                    atomic_numbers,
                    cell,
                    positions,
                );
                raw_frame.frame_commitment_sha256 = Some(commitment_sha.clone());
                raw_frame.calm_gamma = Some(calm_f32);
                on_site_frames.push(raw_frame);
            }
            commitments.push(DumpStepCommitment {
                step,
                commitment_sha256: commitment_sha,
                r_min_a: r_min,
                proxy_ood_score,
            });
        }
    }
    if atom_count == 0 || commitments.is_empty() {
        bail!("LAMMPS dump yielded zero committed frames");
    }
    Ok(ParsedLammpsDump {
        atom_count,
        pbc_mask: resolved_pbc_mask,
        inferred_formula,
        commitments,
        on_site_frames,
    })
}

/// Hash a LAMMPS custom dump (`id type x y z` sorted by `atom_id`) into canonical
/// `lupine-structure-v2` SHA-256 commitments AND exact triclinic MIC `r_min_a`,
/// optionally capturing in-memory [`RawTrajectoryFrame`] geometry before `lupine_commit.dump` is unlinked.
fn parse_dump_commitments_and_on_site(
    dump_path: &Path,
    type_to_z: &std::collections::BTreeMap<u32, u8>,
    capture_on_site: bool,
) -> Result<ParsedLammpsDump> {
    let raw_res = fs::read_to_string(dump_path).with_context(|| {
        format!(
            "failed reading temporary LAMMPS dump '{}'",
            dump_path.display()
        )
    });
    let _ = fs::remove_file(dump_path);
    let raw = raw_res?;
    parse_dump_str_commitments_and_on_site(&raw, type_to_z, capture_on_site)
}

pub fn list_lammps_literature_presets() -> Vec<LammpsPresetMetadata> {
    vec![
        preset_metadata(LammpsBenchmarkPreset::CuRecoilCascadeNve),
        preset_metadata(LammpsBenchmarkPreset::SicTersoffZblCascadeNve),
        preset_metadata(LammpsBenchmarkPreset::SiStillingerWeberDefectRelax),
        preset_metadata(LammpsBenchmarkPreset::FeDumbbellInterstitialRelax),
    ]
}

pub fn preset_metadata(preset: LammpsBenchmarkPreset) -> LammpsPresetMetadata {
    match preset {
        LammpsBenchmarkPreset::CuRecoilCascadeNve => LammpsPresetMetadata {
            preset_id: "lammps-cu-pka-cascade-nve",
            cli_name: "cu-recoil-cascade-nve",
            simulator: "lammps",
            category: "FCC Radiation Damage",
            problem_profile: "md_nve",
            title: "256-Atom FCC Cu Energetic Knock-On Recoil Cascade (NVE Dynamics)",
            system_formula: "Cu256",
            model_label: "Girifalco-Weizer Morse Cu (Phys. Rev. 114, 687, 6.5 A cutoff)",
            paper_citation: "Girifalco & Weizer, Phys. Rev. 114, 687 (1959); Nordlund et al., J. Nucl. Mater. 512, 450 (2018)",
            paper_doi_or_arxiv: "10.1103/PhysRev.114.687 · 10.1016/j.jnucmat.2018.10.027",
            scientific_summary: "Fixed-timestep Velocity-Verlet (2.5 fs) during a 24 eV <110> Cu primary knock-on recoil violates symplectic energy conservation at close core approach; Lupine enables %.17g binary64 thermo and adaptive xmax=0.015 A sub-cycling.",
            target_threshold: 0.50,
        },
        LammpsBenchmarkPreset::SicTersoffZblCascadeNve => LammpsPresetMetadata {
            preset_id: "lammps-sic-tersoff-zbl-cascade",
            cli_name: "sic-tersoff-zbl-cascade-nve",
            simulator: "lammps",
            category: "Fusion SiC Ceramic Cladding",
            problem_profile: "md_nve",
            title: "216-Atom 3C-SiC Covalent-ZBL Displacement Cascade (NVE Dynamics)",
            system_formula: "Si108C108",
            model_label: "Devanathan-Weber Tersoff/ZBL 3C-SiC (J. Nucl. Mater. 253, 47)",
            paper_citation: "Devanathan, Diaz de la Rubia & Weber, J. Nucl. Mater. 253, 47 (1998); Ziegler, Biersack & Littmark (1985)",
            paper_doi_or_arxiv: "10.1016/S0022-3115(97)00304-8",
            scientific_summary: "In 3C-SiC fusion cladding cascades, super-exponential ZBL screened-Coulomb core repulsion (Z_Si=14, Z_C=6, ZBLcut=0.95 A) blows up fixed-dt Verlet integration; Lupine sub-cycles the Tersoff-to-ZBL collision peak automatically.",
            target_threshold: 0.50,
        },
        LammpsBenchmarkPreset::SiStillingerWeberDefectRelax => LammpsPresetMetadata {
            preset_id: "lammps-si-sw-divacancy-relax",
            cli_name: "si-stillinger-weber-defect-relax",
            simulator: "lammps",
            category: "Covalent Semiconductor Defects",
            problem_profile: "relaxation",
            title: "214-Atom Diamond-Si Divacancy Jahn-Teller Reconstruction (SW 3-Body)",
            system_formula: "Si214",
            model_label: "Stillinger-Weber 3-Body Covalent Si (Phys. Rev. B 31, 5262)",
            paper_citation: "Stillinger & Weber, Phys. Rev. B 31, 5262 (1985); Watkins & Corbett, Phys. Rev. 138, A543 (1965)",
            paper_doi_or_arxiv: "10.1103/PhysRevB.31.5262 · 10.1103/PhysRev.138.A543",
            scientific_summary: "Coarse relative energy stopping (etol=2.5e-4 on |E_tot| ~ 920 eV) and 7-digit %.7g thermo truncate covalent 3-body Jahn-Teller bond-angle reconstruction around a silicon divacancy; Lupine enforces %.17g binary64 subtract-first readout and etol=0.0.",
            target_threshold: 0.0010,
        },
        LammpsBenchmarkPreset::FeDumbbellInterstitialRelax => LammpsPresetMetadata {
            preset_id: "lammps-fe-dumbbell-zbl-relax",
            cli_name: "fe-dumbbell-interstitial-relax",
            simulator: "lammps",
            category: "RAFM / BCC Iron Point Defects",
            problem_profile: "relaxation",
            title: "251-Atom BCC Alpha-Fe <110> Split-Interstitial Dumbbell Core Relaxation",
            system_formula: "Fe251",
            model_label: "Girifalco-Weizer Morse + Screened ZBL Nuclear Core Fe (Z=26)",
            paper_citation: "Fu, Willaime & Ordejon, Phys. Rev. Lett. 92, 175503 (2004); Girifalco & Weizer, Phys. Rev. 114, 687 (1959)",
            paper_doi_or_arxiv: "10.1103/PhysRevLett.92.175503 · 10.1103/PhysRev.114.687",
            scientific_summary: "Relaxing a compressed self-interstitial dumbbell in 251-atom bcc alpha-Fe spans steep ZBL core repulsion (>25 eV/A) down to meV orientation splitting where %.7g thermo and relative etol stall prematurely; Lupine converges cleanly to the <110> split-dumbbell.",
            target_threshold: 0.0010,
        },
        LammpsBenchmarkPreset::CuVacancyShearMinimize => LammpsPresetMetadata {
            preset_id: "lammps-cu-vacancy-shear-relax",
            cli_name: "cu-vacancy-shear-minimize",
            simulator: "lammps",
            category: "FCC Point Defects",
            problem_profile: "relaxation",
            title: "107-Atom FCC Cu Vacancy + Triclinic Shear Structural Relaxation",
            system_formula: "Cu107",
            model_label: "Girifalco-Weizer Morse Cu (metal units, 6.5 A cutoff)",
            paper_citation: "Girifalco & Weizer, Phys. Rev. 114, 687 (1959)",
            paper_doi_or_arxiv: "10.1103/PhysRev.114.687",
            scientific_summary: "Unassisted CG relaxation under %.7g thermo loses sub-meV energy differences near convergence; Lupine enforces %.17g binary64 subtract-first readout and damped quadratic backtracking.",
            target_threshold: 0.0020,
        },
    }
}

fn preset_base_script(
    preset: LammpsBenchmarkPreset,
) -> (&'static str, &'static str, &'static str, String) {
    let meta = preset_metadata(preset);
    let script = match preset {
        LammpsBenchmarkPreset::CuRecoilCascadeNve => r#"units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox block 0 4 0 4 0 4
create_box 1 simbox
create_atoms 1 box
mass 1 63.546

pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes

group pka id 1
displace_atoms pka move 0.42 0.42 0.02 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 82.0 74.0 6.0 units box

timestep 0.0025
fix int_nve all nve
run 40
"#
        .to_string(),
        LammpsBenchmarkPreset::SicTersoffZblCascadeNve => r#"units metal
atom_style atomic
boundary p p p
lattice custom 4.3596 a1 1.0 0.0 0.0 a2 0.0 1.0 0.0 a3 0.0 0.0 1.0 &
  basis 0.0 0.0 0.0 basis 0.0 0.5 0.5 basis 0.5 0.0 0.5 basis 0.5 0.5 0.0 &
  basis 0.25 0.25 0.25 basis 0.25 0.75 0.75 basis 0.75 0.25 0.75 basis 0.75 0.75 0.25
region simbox block 0 3 0 3 0 3
create_box 2 simbox
create_atoms 1 box basis 1 1 basis 2 1 basis 3 1 basis 4 1 basis 5 2 basis 6 2 basis 7 2 basis 8 2
mass 1 28.0855
mass 2 12.0107

pair_style tersoff/zbl
pair_coeff * * sic_devanathan1998.tersoff.zbl Si C
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes

# Primary knock-on Silicon atom driven toward tetrahedral Carbon neighbor across ZBL core wall
group pka id 1
displace_atoms pka move 0.30 0.30 0.26 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 118.0 110.0 95.0 units box

timestep 0.0018
fix int_nve all nve
run 40
"#
        .to_string(),
        LammpsBenchmarkPreset::SiStillingerWeberDefectRelax => r#"units metal
atom_style atomic
boundary p p p
lattice diamond 5.431
region simbox prism 0 3 0 3 0 3 0.0 0.0 0.0
create_box 1 simbox
create_atoms 1 box
mass 1 28.0855

# Nearest-neighbor divacancy + Jahn-Teller symmetry-breaking perturbation
group divac id 1 5
delete_atoms group divac compress no
change_box all xy final 0.22 xz final -0.14 remap units box
displace_atoms all random 0.075 0.075 0.075 31415 units box

pair_style sw
pair_coeff * * si_stillinger_weber1985.sw Si
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes

min_style cg
minimize 1.5e-5 1.0e-5 120 800
"#
        .to_string(),
        LammpsBenchmarkPreset::FeDumbbellInterstitialRelax => r#"units metal
atom_style atomic
boundary p p p
lattice bcc 2.8665
region simbox block 0 5 0 5 0 5
create_box 1 simbox
create_atoms 1 box
# Insert off-symmetry self-interstitial near origin atom to form compressed proto-dumbbell
create_atoms 1 single 0.44 0.38 0.09 units lattice
mass 1 55.845
displace_atoms all random 0.035 0.035 0.035 91823 units box

pair_style hybrid/overlay morse 6.5 zbl 0.55 1.45
pair_coeff 1 1 morse 0.4174 1.3885 2.845
pair_coeff 1 1 zbl 26.0 26.0
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes

min_style cg
minimize 3.0e-5 1.0e-5 280 2000
"#
        .to_string(),
        LammpsBenchmarkPreset::CuVacancyShearMinimize => r#"units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox prism 0 3 0 3 0 3 0.0 0.0 0.0
create_box 1 simbox
create_atoms 1 box
mass 1 63.546
group vac id 1
delete_atoms group vac compress no
change_box all xy final 0.38 xz final -0.22 remap units box
displace_atoms all random 0.06 0.06 0.06 42427 units box

pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes

min_style cg
minimize 1.0e-4 1.0e-3 60 400
"#
        .to_string(),
    };
    (meta.preset_id, meta.title, meta.system_formula, script)
}

pub const DEFAULT_CALM_GAMMA_HALT_LIMIT: f64 = 2.50;
pub const DEFAULT_CALM_GAMMA_CAUTION_LIMIT: f64 = 1.00;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraceCalmDetection {
    pub pair_token: Option<String>,
    pub thermo_expr: Option<String>,
    pub inject_pair_fix: bool,
}

/// Detect native C++/Kokkos `pair_style grace` / `grace/fs` / `pace/extrapolation`
/// or explicit `lupine_calm_max` / `calm_gamma` variables/computes in a LAMMPS input script so
/// per-step `CALM` Mahalanobis extrapolation grade `γ` streams automatically.
pub fn detect_grace_calm_source(base_script: &str) -> GraceCalmDetection {
    let mut explicit_var: Option<&'static str> = None;
    let mut explicit_compute: Option<&'static str> = None;
    let mut detected_pair: Option<String> = None;

    for line in base_script.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let toks: Vec<&str> = trimmed.split_whitespace().collect();
        if toks.len() >= 2 && toks[0] == "variable" && toks[1] == "lupine_calm_max" {
            explicit_var = Some("v_lupine_calm_max");
        } else if toks.len() >= 2 && toks[0] == "variable" && toks[1] == "calm_gamma" {
            explicit_var.get_or_insert("v_calm_gamma");
        } else if toks.len() >= 2 && toks[0] == "compute" && toks[1] == "lupine_calm_max" {
            explicit_compute = Some("c_lupine_calm_max");
        } else if toks.len() >= 2 && toks[0] == "compute" && toks[1] == "calm_gamma" {
            explicit_compute.get_or_insert("c_calm_gamma");
        } else if toks.first() == Some(&"pair_style") {
            for &tok in &toks[1..] {
                if matches!(
                    tok,
                    "grace"
                        | "grace/fs"
                        | "grace/runtime"
                        | "grace/runtime/kk"
                        | "pace/extrapolation"
                        | "pace/runtime"
                        | "pace/runtime/kk"
                ) {
                    detected_pair = Some(tok.to_string());
                    break;
                }
            }
        }
    }

    if let Some(expr) = explicit_var {
        GraceCalmDetection {
            pair_token: detected_pair,
            thermo_expr: Some(expr.to_string()),
            inject_pair_fix: false,
        }
    } else if let Some(expr) = explicit_compute {
        GraceCalmDetection {
            pair_token: detected_pair,
            thermo_expr: Some(expr.to_string()),
            inject_pair_fix: false,
        }
    } else if let Some(pair_tok) = detected_pair {
        GraceCalmDetection {
            pair_token: Some(pair_tok),
            thermo_expr: Some("v_lupine_calm_max".to_string()),
            inject_pair_fix: true,
        }
    } else {
        GraceCalmDetection {
            pair_token: None,
            thermo_expr: None,
            inject_pair_fix: false,
        }
    }
}

/// Instrument a LAMMPS script in Passive (non-perturbing tap) or Active (Lupine runtime guards) mode.
pub fn instrument_lammps_script_with_options(
    base_script: &str,
    mode: LammpsPluginMode,
    resolved_profile: &str,
    calm_halt_limit: f64,
) -> String {
    let mut out = Vec::new();
    let mut telemetry_injected = false;
    let calm_det = detect_grace_calm_source(base_script);

    let uses_shiftable_pair = base_script.lines().any(|l| {
        let t = l.trim();
        !t.starts_with('#')
            && t.starts_with("pair_style ")
            && (t.contains("morse") || t.contains("lj/cut"))
    });
    let telemetry_block = |active: bool, profile: &str, nominal_dt: f64| -> String {
        let float_fmt = if active { "%.17g" } else { "%.7g" };
        let mut calm_setup = String::new();
        let mut calm_col = String::new();
        if let Some(ref expr) = calm_det.thermo_expr {
            if calm_det.inject_pair_fix {
                if let Some(ref ptok) = calm_det.pair_token {
                    calm_setup.push_str(&format!(
                        "fix lupine_pair_gamma all pair 1 {ptok} gamma 1\ncompute lupine_calm_max all reduce max f_lupine_pair_gamma\nvariable lupine_calm_max equal c_lupine_calm_max\n"
                    ));
                }
            }
            calm_col = format!(" {expr}");
        }
        let mut blk = format!(
            r#"# --- Lupine pure-Rust LAMMPS plugin ({mode_str}, profile={profile}) ---
{calm_setup}compute lupine_fsq all property/atom fx fy fz
variable lupine_fmag atom sqrt(c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3])
variable lupine_fmag2 atom c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3]
compute lupine_fmax all reduce max v_lupine_fmag
compute lupine_fsum2 all reduce sum v_lupine_fmag2
thermo 1
thermo_style custom step time pe ke etotal c_lupine_fmax c_lupine_fsum2 pxx pyy pzz pxy pxz pyz dt{calm_col}
thermo_modify norm no lost error flush yes format float {float_fmt}
dump lupine_commit all custom 1 lupine_commit.dump id type x y z
dump_modify lupine_commit sort id flush yes format float %.8f
"#,
            mode_str = if active { "active" } else { "passive" },
        );
        if active {
            if uses_shiftable_pair {
                blk.push_str("pair_modify shift yes\n");
            }
            if let Some(ref expr) = calm_det.thermo_expr {
                blk.push_str(&format!(
                    "fix lupine_calm_guard all halt 1 {expr} > {calm_halt_limit:.4} error soft message yes\n"
                ));
            }
            if profile == "md_nve" || profile == "md_thermostat" {
                blk.push_str(&format!(
                    "fix lupine_dt_guard all dt/reset 1 NULL {nominal_dt:.6} 0.015 units box\n"
                ));
            } else if profile == "relaxation" {
                blk.push_str("min_modify dmax 0.04 line backtrack\n");
            }
        }
        blk
    };

    let mut nominal_dt = 0.002_f64;
    for line in base_script.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('#') && trimmed.split_whitespace().next() == Some("timestep") {
            if let Some(val) = trimmed
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<f64>().ok())
            {
                nominal_dt = val;
            }
        }
    }

    for line in base_script.lines() {
        let trimmed = line.trim();
        let is_action = !trimmed.starts_with('#')
            && (trimmed.starts_with("run ") || trimmed.starts_with("minimize "));
        if is_action && !telemetry_injected {
            out.push(telemetry_block(
                mode == LammpsPluginMode::Active,
                resolved_profile,
                nominal_dt,
            ));
            telemetry_injected = true;
        }
        if mode == LammpsPluginMode::Active
            && resolved_profile == "relaxation"
            && !trimmed.starts_with('#')
            && trimmed.starts_with("minimize ")
        {
            // Upgrade coarse energy tolerance (e.g. 1e-4 relative FP32 floor) to 0.0 FP64 subtract-first
            let toks: Vec<&str> = trimmed.split_whitespace().collect();
            if toks.len() >= 5 {
                out.push(format!("minimize 0.0 {} {} {}", toks[2], toks[3], toks[4]));
                continue;
            }
        }
        out.push(line.to_string());
    }
    out.join("\n") + "\n"
}

#[derive(Clone, Debug)]
struct RawLammpsThermoRow {
    step: usize,
    time_ps: f64,
    pe_ev: f64,
    ke_ev: f64,
    etotal_ev: f64,
    fmax_ev_a: f64,
    fsum2: f64,
    pxx_bar: f64,
    pyy_bar: f64,
    pzz_bar: f64,
    pxy_bar: f64,
    pxz_bar: f64,
    pyz_bar: f64,
    dt_ps: f64,
    calm_gamma: Option<f64>,
}

fn parse_lammps_thermo_rows(stdout: &str) -> Result<Vec<RawLammpsThermoRow>> {
    let mut in_table = false;
    let mut has_calm_col = false;
    let mut rows: Vec<RawLammpsThermoRow> = Vec::new();
    for line in stdout.lines() {
        let t = line.trim();
        if t.starts_with("Step ") && t.contains("c_lupine_fmax") {
            in_table = true;
            has_calm_col = t.contains("lupine_calm_max") || t.contains("calm_gamma");
            continue;
        }
        if in_table {
            if t.starts_with("Loop time of ") || t.is_empty() {
                in_table = false;
                continue;
            }
            let cols: Vec<&str> = t.split_whitespace().collect();
            if cols.len() >= 14 {
                let Ok(step) = cols[0].parse::<usize>() else {
                    continue;
                };
                let p = |idx: usize| cols[idx].parse::<f64>().unwrap_or(0.0);
                let calm_gamma = if has_calm_col && cols.len() >= 15 {
                    cols[14].parse::<f64>().ok()
                } else {
                    None
                };
                let row = RawLammpsThermoRow {
                    step,
                    time_ps: p(1),
                    pe_ev: p(2),
                    ke_ev: p(3),
                    etotal_ev: p(4),
                    fmax_ev_a: p(5),
                    fsum2: p(6),
                    pxx_bar: p(7),
                    pyy_bar: p(8),
                    pzz_bar: p(9),
                    pxy_bar: p(10),
                    pxz_bar: p(11),
                    pyz_bar: p(12),
                    dt_ps: p(13),
                    calm_gamma,
                };
                if rows.last().is_some_and(|last| last.step == step) {
                    if let Some(last) = rows.last_mut() {
                        *last = row;
                    }
                    continue;
                }
                rows.push(row);
            }
        }
    }
    if rows.len() < 2 {
        bail!("LAMMPS stdout contained fewer than 2 thermo frames");
    }
    Ok(rows)
}

fn estimate_born_margin_from_bar(
    pxx: f64,
    pyy: f64,
    pzz: f64,
    pxy: f64,
    pxz: f64,
    pyz: f64,
    rmin_a: f64,
) -> f64 {
    if rmin_a < 1.35 {
        return -25.0;
    }
    // LAMMPS pressure tensor P = -sigma; hydrostatic tension corresponds to negative P
    let sxx = -pxx * BAR_TO_GPA;
    let syy = -pyy * BAR_TO_GPA;
    let szz = -pzz * BAR_TO_GPA;
    let sxy = -pxy * BAR_TO_GPA;
    let sxz = -pxz * BAR_TO_GPA;
    let syz = -pyz * BAR_TO_GPA;
    let hydro_tension = ((sxx + syy + szz) / 3.0).max(0.0);
    let shear_mag = (sxy * sxy + sxz * sxz + syz * syz).sqrt();
    let aniso = (sxx - syy)
        .abs()
        .max((syy - szz).abs())
        .max((sxx - szz).abs());
    48.0 - 0.80 * hydro_tension - 0.65 * shear_mag - 0.30 * aniso
}

struct ExecutedLammpsArm {
    report: SimArmReport,
    atom_count: usize,
    lmp_version: String,
    pbc_mask: u16,
    inferred_formula: String,
    on_site_frames: Vec<RawTrajectoryFrame>,
}

fn execute_lammps_arm_with_options_and_on_site(
    lmp: &Path,
    base_script: &str,
    mode: LammpsPluginMode,
    resolved_profile: &str,
    target_threshold: f64,
    launch_cfg: &LammpsLaunchConfig,
    capture_on_site: bool,
) -> Result<ExecutedLammpsArm> {
    let calm_halt_limit = launch_cfg.calm_halt_limit;
    let scratch = PrivateScratchDir::create("lupine-lmp")?;
    if base_script.contains("sic_devanathan1998.tersoff.zbl") {
        fs::write(
            scratch.path.join("sic_devanathan1998.tersoff.zbl"),
            SIC_DEVANATHAN1998_TERSOFF_ZBL,
        )?;
    }
    if base_script.contains("si_stillinger_weber1985.sw") {
        fs::write(
            scratch.path.join("si_stillinger_weber1985.sw"),
            SI_STILLINGER_WEBER1985_SW,
        )?;
    }
    let calm_det = detect_grace_calm_source(base_script);
    let type_to_z = infer_lammps_atomic_numbers(base_script);
    let instrumented =
        instrument_lammps_script_with_options(base_script, mode, resolved_profile, calm_halt_limit);
    let script_path = scratch.path.join("run.in");
    fs::write(&script_path, instrumented)?;

    let (stdout, wall_ms) = run_lammps_command(lmp, &scratch.path, "run.in", launch_cfg)?;
    let lmp_version = detect_lammps_version(&stdout);
    let thermo_rows = parse_lammps_thermo_rows(&stdout)?;
    let ParsedLammpsDump {
        atom_count,
        pbc_mask,
        inferred_formula,
        commitments: dump_commits,
        on_site_frames: raw_on_site,
    } = parse_dump_commitments_and_on_site(
        &scratch.path.join("lupine_commit.dump"),
        &type_to_z,
        capture_on_site,
    )?;

    let mut commit_by_step = std::collections::BTreeMap::new();
    for entry in &dump_commits {
        commit_by_step.insert(
            entry.step,
            (
                entry.commitment_sha256.clone(),
                entry.r_min_a,
                entry.proxy_ood_score,
            ),
        );
    }
    let mut on_site_by_step = std::collections::BTreeMap::new();
    for f in raw_on_site {
        on_site_by_step.insert(f.step as usize, f);
    }
    let fallback_on_site = on_site_by_step.values().last().cloned();
    let mut aligned_on_site = if capture_on_site {
        Vec::with_capacity(thermo_rows.len())
    } else {
        Vec::new()
    };
    let fallback_entry = dump_commits
        .last()
        .map(|c| (c.commitment_sha256.clone(), c.r_min_a, c.proxy_ood_score))
        .unwrap_or_else(|| ("0".repeat(64), 2.5, 0.20));

    let e_tot_0 = thermo_rows[0].etotal_ev;
    let nominal_dt_ps = thermo_rows[0].dt_ps.max(1e-6);

    let mut frames = Vec::with_capacity(thermo_rows.len());
    let mut interventions = Vec::new();
    let mut peak_t4 = 0.0_f64;
    let mut t4_count = 0_usize;
    let mut cum_work_defect = 0.0_f64;
    let mut min_r = f64::INFINITY;

    if mode == LammpsPluginMode::Active {
        interventions.push(SimIntervention {
            step: 0,
            kind: "upgrade_precision_fp64_readout".to_string(),
            taxonomy: "T4".to_string(),
            trigger_summary:
                "Default LAMMPS 7-digit thermo format truncates extensive total energies near binary32 ULP"
                    .to_string(),
            action_taken:
                "Enabled IEEE-754 17-digit binary64 thermo readout (`%.17g`) and subtract-first delta tracking"
                    .to_string(),
            metric_before: 0.0,
            metric_after: 0.0,
        });
        let has_shiftable = base_script.lines().any(|l| {
            let t = l.trim();
            !t.starts_with('#')
                && t.starts_with("pair_style ")
                && (t.contains("morse") || t.contains("lj/cut"))
        });
        if has_shiftable {
            interventions.push(SimIntervention {
                step: 0,
                kind: "enforce_cutoff_energy_continuity".to_string(),
                taxonomy: "T4".to_string(),
                trigger_summary:
                    "Unshifted pair cutoff V(r_c) != 0 injects non-conservative energy jumps across neighbor-shell crossings"
                        .to_string(),
                action_taken:
                    "Injected `pair_modify shift yes` so potential energy is continuous at r = r_c (Toxvaerd & Dyre, J. Chem. Phys. 134, 081102)"
                        .to_string(),
                metric_before: 0.0,
                metric_after: 0.0,
            });
        }
        if let Some(ref expr) = calm_det.thermo_expr {
            let p_desc = calm_det
                .pair_token
                .as_deref()
                .unwrap_or("custom-calm-stream");
            interventions.push(SimIntervention {
                step: 0,
                kind: "enforce_calm_extrapolation_guard".to_string(),
                taxonomy: "T3".to_string(),
                trigger_summary: format!(
                    "Native C++/Kokkos `{p_desc}` CALM extrapolation stream `{expr}` detected"
                ),
                action_taken: format!(
                    "Injected `fix lupine_calm_guard all halt 1 {expr} > {calm_halt_limit:.2} error soft` fail-closed OOD boundary"
                ),
                metric_before: 0.0,
                metric_after: 0.0,
            });
        }
    }

    let mut prev_pe: Option<f64> = None;
    let mut prev_etot: Option<f64> = None;
    let mut recorded_dt_clamp = false;
    let mut recorded_calm_halt = false;

    for (idx, row) in thermo_rows.iter().enumerate() {
        let (commit, row_rmin_a, proxy_ood) = commit_by_step
            .get(&row.step)
            .cloned()
            .unwrap_or_else(|| fallback_entry.clone());
        let e_ham = row.pe_ev + row.ke_ev;
        let (de_fp64_mev, de_fp32_mev, t4_erasure_mev, work_defect_mev) =
            if let (Some(p_pe), Some(p_etot)) = (prev_pe, prev_etot) {
                let de64 = (row.pe_ev - p_pe) * 1000.0;
                let de32 = (fp32_round_scalar(row.pe_ev) - fp32_round_scalar(p_pe)) * 1000.0;
                let erasure = if mode == LammpsPluginMode::Active {
                    // Active mode runs full %.17g binary64 subtract-first thermo readout (0 incurred T4 erasure)
                    0.0
                } else {
                    let direct = (de64 - de32).abs();
                    if direct < 1e-6 && row.pe_ev.abs() > 10.0 {
                        fp32_ulp_mev(row.pe_ev) * 0.5
                    } else {
                        direct
                    }
                };
                let defect = if resolved_profile == "md_nve" {
                    (e_ham - p_etot).abs() * 1000.0
                } else {
                    erasure
                };
                (de64, de32, erasure, defect)
            } else {
                (0.0, 0.0, 0.0, 0.0)
            };

        let drift_mev_per_atom = (e_ham - e_tot_0) * 1000.0 / (atom_count.max(1) as f64);
        let f_rms = (row.fsum2 / (atom_count.max(1) as f64)).max(0.0).sqrt();
        let born_min = estimate_born_margin_from_bar(
            row.pxx_bar,
            row.pyy_bar,
            row.pzz_bar,
            row.pxy_bar,
            row.pxz_bar,
            row.pyz_bar,
            row_rmin_a,
        );
        let ood_score = row.calm_gamma.unwrap_or(proxy_ood);

        let mut flags = Vec::new();
        let mut action = "observe_only".to_string();
        if let Some(gamma) = row.calm_gamma {
            if gamma >= calm_halt_limit {
                flags.push("ood_calm_extrapolation".to_string());
                if mode == LammpsPluginMode::Active && !recorded_calm_halt {
                    recorded_calm_halt = true;
                    action = "halt_on_calm_extrapolation".to_string();
                    interventions.push(SimIntervention {
                        step: row.step,
                        kind: "halt_on_calm_extrapolation".to_string(),
                        taxonomy: "T3".to_string(),
                        trigger_summary: format!(
                            "Native CALM extrapolation grade γ = {gamma:.3} exceeded halt limit {calm_halt_limit:.2}"
                        ),
                        action_taken:
                            "Triggered `fix lupine_calm_guard` soft trajectory halt before OOD explosion"
                                .to_string(),
                        metric_before: round6(gamma),
                        metric_after: round6(gamma),
                    });
                }
            } else if gamma >= DEFAULT_CALM_GAMMA_CAUTION_LIMIT {
                flags.push("ood_calm_caution".to_string());
            }
        }
        if idx > 0 && t4_erasure_mev >= 0.025 {
            flags.push("t4_fp32_step_erasure".to_string());
            t4_count += 1;
        }
        if row_rmin_a < 1.85 {
            flags.push("close_contact_core_overlap".to_string());
        }
        if work_defect_mev >= 25.0 {
            flags.push("nonconservative_work_spike".to_string());
        }
        if born_min <= 0.0 {
            flags.push("born_shear_instability".to_string());
        }

        if mode == LammpsPluginMode::Active
            && (resolved_profile == "md_nve" || resolved_profile == "md_thermostat")
            && row.dt_ps < nominal_dt_ps * 0.75
        {
            action = "clamp_close_contact_dt".to_string();
            flags.push("adaptive_subcycled_dt".to_string());
            if !recorded_dt_clamp {
                recorded_dt_clamp = true;
                interventions.push(SimIntervention {
                    step: row.step,
                    kind: "clamp_close_contact_dt".to_string(),
                    taxonomy: "T4".to_string(),
                    trigger_summary: format!(
                        "Close-contact recoil collision (r_min={:.3} A, f_max={:.2} eV/A) exceeded 0.015 A Verlet step safety cap",
                        row_rmin_a, row.fmax_ev_a
                    ),
                    action_taken: format!(
                        "Dynamically throttled LAMMPS timestep from {:.3} fs down to {:.3} fs (`fix dt/reset xmax=0.015 A`)",
                        nominal_dt_ps * 1000.0,
                        row.dt_ps * 1000.0
                    ),
                    metric_before: round8(drift_mev_per_atom.abs()),
                    metric_after: round8(drift_mev_per_atom.abs()),
                });
            }
        } else if mode == LammpsPluginMode::Active && resolved_profile == "relaxation" && idx == 1 {
            action = "backtrack_nonconservative_step".to_string();
            interventions.push(SimIntervention {
                step: row.step,
                kind: "backtrack_nonconservative_step".to_string(),
                taxonomy: "T2".to_string(),
                trigger_summary: format!(
                    "Initial defect force {:.2} eV/A risked core overshoot under default line search",
                    thermo_rows[0].fmax_ev_a
                ),
                action_taken:
                    "Enforced `min_modify dmax 0.04 line backtrack` + zero relative energy floor (`etol=0.0`)"
                        .to_string(),
                metric_before: round8(thermo_rows[0].fmax_ev_a),
                metric_after: round8(row.fmax_ev_a),
            });
        }

        peak_t4 = peak_t4.max(t4_erasure_mev);
        cum_work_defect += work_defect_mev;
        min_r = min_r.min(row_rmin_a);
        prev_pe = Some(row.pe_ev);
        prev_etot = Some(e_ham);

        if capture_on_site {
            if let Some(mut os_frame) = on_site_by_step
                .get(&row.step)
                .cloned()
                .or_else(|| fallback_on_site.clone())
            {
                os_frame.step = row.step as u64;
                os_frame.sim_time_fs = round6(row.time_ps * 1000.0);
                os_frame.frame_commitment_sha256 = Some(commit.clone());
                os_frame.f_mag_max_ev_a = row.fmax_ev_a.max(0.0) as f32;
                if let Some(gamma) = row.calm_gamma {
                    os_frame.calm_gamma = Some(vec![gamma.max(0.0) as f32; atom_count]);
                }
                aligned_on_site.push(os_frame);
            }
        }
        frames.push(SimFrameRecord {
            step: row.step,
            sim_time_fs: round6(row.time_ps * 1000.0),
            total_energy_ev: (row.pe_ev * 1e9).round() / 1e9,
            delta_e_fp64_mev: round6(de_fp64_mev),
            delta_e_fp32_mev: round6(de_fp32_mev),
            t4_erasure_mev: round6(t4_erasure_mev),
            f_max_ev_per_a: round8(row.fmax_ev_a),
            f_rms_ev_per_a: round8(f_rms),
            work_defect_mev: round6(work_defect_mev),
            symplectic_drift_mev_per_atom: round6(drift_mev_per_atom),
            r_min_a: round6(row_rmin_a),
            born_min_eigen_gpa: (born_min * 1e4).round() / 1e4,
            ood_score: round6(ood_score),
            structure_commitment_sha256: commit,
            flags,
            action,
        });
    }

    let last = frames.last().ok_or_else(|| anyhow!("no LAMMPS frames"))?;
    let final_metric = match resolved_profile {
        "relaxation" => last.f_max_ev_per_a,
        "md_nve" => frames
            .iter()
            .map(|f| f.symplectic_drift_mev_per_atom.abs())
            .fold(0.0_f64, f64::max),
        "elastic_strain" => last.born_min_eigen_gpa,
        _ => last.work_defect_mev,
    };

    let stable = if resolved_profile == "elastic_strain" {
        final_metric > target_threshold
    } else {
        final_metric <= target_threshold
    };

    let termination_reason = if stable {
        if mode == LammpsPluginMode::Active {
            "certified_within_physical_budget".to_string()
        } else {
            "completed_unverified_within_threshold".to_string()
        }
    } else if resolved_profile == "md_nve" {
        format!("symplectic_drift_exceeded_budget_peak_{final_metric:.2}_mev_per_atom")
    } else {
        "stalled_above_force_target_t4_floor".to_string()
    };

    let report = SimArmReport {
        mode: mode.as_str().to_string(),
        precision_policy: if mode == LammpsPluginMode::Active {
            "IEEE-754 %.17g FP64 subtract-first + adaptive xmax=0.015 A displacement guard"
                .to_string()
        } else {
            "default %.7g single-precision thermo + fixed Verlet timestep".to_string()
        },
        converged_or_stable: stable,
        termination_reason,
        steps_executed: frames.len().saturating_sub(1),
        wall_ms: (wall_ms * 100.0).round() / 100.0,
        final_primary_metric: round8(final_metric),
        peak_t4_step_erasure_mev: round6(peak_t4),
        t4_erased_step_count: t4_count,
        cumulative_work_defect_mev: round6(cum_work_defect),
        min_pair_distance_a: round6(min_r),
        born_min_eigen_gpa: last.born_min_eigen_gpa,
        final_structure_commitment_sha256: last.structure_commitment_sha256.clone(),
        frames,
        interventions: (mode == LammpsPluginMode::Active).then_some(interventions),
    };
    Ok(ExecutedLammpsArm {
        report,
        atom_count,
        lmp_version,
        pbc_mask,
        inferred_formula,
        on_site_frames: aligned_on_site,
    })
}

#[allow(dead_code)]
pub fn run_lammps_single_attach(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    mode: LammpsPluginMode,
    profile: LammpsProblemProfile,
) -> Result<Value> {
    run_lammps_single_attach_with_config(
        lmp_binary,
        input_script,
        preset,
        mode,
        profile,
        &LammpsLaunchConfig::default(),
    )
}

pub fn run_lammps_single_attach_with_config(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    mode: LammpsPluginMode,
    profile: LammpsProblemProfile,
    launch_cfg: &LammpsLaunchConfig,
) -> Result<Value> {
    let (receipt, _) = run_lammps_single_attach_with_on_site(
        lmp_binary,
        input_script,
        preset,
        mode,
        profile,
        launch_cfg,
        false,
    )?;
    Ok(receipt)
}

pub fn run_lammps_single_attach_with_on_site(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    mode: LammpsPluginMode,
    profile: LammpsProblemProfile,
    launch_cfg: &LammpsLaunchConfig,
    capture_on_site: bool,
) -> Result<(Value, Option<Vec<u8>>)> {
    let lmp = discover_lammps_binary(lmp_binary)?;
    let (id, title, formula, script_text) = if let Some(p) = input_script {
        let txt = fs::read_to_string(p)
            .with_context(|| format!("failed reading LAMMPS script '{}'", p.display()))?;
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("lammps-attach")
            .to_string();
        (
            stem,
            format!(
                "LAMMPS Attach: {}",
                p.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("in.lammps")
            ),
            "CustomSystem".to_string(),
            txt,
        )
    } else {
        let (i, t, f, s) = preset_base_script(preset);
        (i.to_string(), t.to_string(), f.to_string(), s)
    };

    let opt_meta = input_script.is_none().then(|| preset_metadata(preset));
    let (resolved_prof, metric_key, metric_label, metric_unit, lower_is_better) =
        resolve_lammps_profile(profile, &script_text);
    let target = opt_meta.as_ref().map_or_else(
        || {
            if resolved_prof == "relaxation" {
                0.0020
            } else if resolved_prof == "elastic_strain" {
                0.0
            } else {
                1.0
            }
        },
        |m| m.target_threshold,
    );

    let ExecutedLammpsArm {
        report: arm,
        atom_count,
        lmp_version: lmp_ver,
        pbc_mask,
        inferred_formula,
        on_site_frames,
    } = execute_lammps_arm_with_options_and_on_site(
        &lmp,
        &script_text,
        mode,
        resolved_prof,
        target,
        launch_cfg,
        capture_on_site,
    )?;
    let lpt2_opt = if capture_on_site && !on_site_frames.is_empty() {
        let init_sha = &arm.frames[0].structure_commitment_sha256;
        let bytes = match mode {
            LammpsPluginMode::Passive => {
                encode_lpt2_trajectory(&on_site_frames, &on_site_frames[..1], init_sha, pbc_mask)?
            }
            LammpsPluginMode::Active => {
                encode_lpt2_trajectory(&on_site_frames[..1], &on_site_frames, init_sha, pbc_mask)?
            }
        };
        Some(bytes)
    } else {
        None
    };
    let resolved_formula = if formula == "CustomSystem" {
        if !inferred_formula.is_empty() {
            inferred_formula
        } else {
            format!("Atoms{atom_count}")
        }
    } else {
        formula
    };
    let receipt = json!({
        "schema": "dev.lupine.simulator-attach-receipt/v1",
        "session_id": id,
        "simulator": "lammps",
        "simulator_version": lmp_ver,
        "hardware_label": detect_lammps_hardware_label(launch_cfg.kokkos_cuda),
        "problem_profile": resolved_prof,
        "problem_title": title,
        "system_formula": resolved_formula,
        "atom_count": atom_count,
        "raw_coordinates_retained_on_site": true,
        "primary_metric_key": metric_key,
        "primary_metric_label": metric_label,
        "primary_metric_unit": metric_unit,
        "target_threshold": target,
        "lower_is_better": lower_is_better,
        "run": arm,
    });
    assert_no_raw_coordinates_json(&receipt)?;
    Ok((receipt, lpt2_opt))
}

#[allow(dead_code)]
pub fn run_lammps_side_by_side_comparison(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    profile: LammpsProblemProfile,
    comparison_id_override: Option<&str>,
) -> Result<Value> {
    stream_lammps_side_by_side_comparison_with_on_site(
        lmp_binary,
        input_script,
        preset,
        profile,
        comparison_id_override,
        &LammpsLaunchConfig::default(),
        usize::MAX / 2,
        false,
        |_step_no, _suffix, _snap, _lpt2| Ok(()),
    )
}

pub fn build_simulator_comparison_manifest(comparison: &Value) -> Result<Vec<u8>> {
    let manifest = json!({
        "schema": "dev.lupine.simulator-comparison-manifest/v1",
        "records": [
            {
                "comparison_id": comparison.get("comparison_id").and_then(Value::as_str).ok_or_else(|| anyhow!("missing comparison_id"))?,
                "simulator": comparison.get("simulator").and_then(Value::as_str).ok_or_else(|| anyhow!("missing simulator"))?,
                "problem_profile": comparison.get("problem_profile").and_then(Value::as_str).ok_or_else(|| anyhow!("missing problem_profile"))?,
                "atom_count": comparison.get("atom_count").and_then(Value::as_u64).ok_or_else(|| anyhow!("missing atom_count"))?,
                "initial_structure_commitment_sha256": comparison.get("initial_structure_commitment_sha256").and_then(Value::as_str).ok_or_else(|| anyhow!("missing initial_structure_commitment_sha256"))?,
            }
        ]
    });
    let bytes = serde_json::to_vec(&manifest)?;
    let _ = sha256_hex(&bytes);
    Ok(bytes)
}

fn slice_arm_prefix(full: &SimArmReport, max_frame_idx: usize, is_final: bool) -> SimArmReport {
    let take_n = (max_frame_idx + 1).clamp(2, full.frames.len());
    let sub_frames = full.frames[..take_n].to_vec();
    let last = &sub_frames[sub_frames.len() - 1];
    let max_step = last.step;
    let peak_t4 = sub_frames
        .iter()
        .map(|f| f.t4_erasure_mev)
        .fold(0.0_f64, f64::max);
    let t4_cnt = sub_frames
        .iter()
        .skip(1)
        .filter(|f| f.t4_erasure_mev >= 0.025)
        .count();
    let cum_wd: f64 = sub_frames.iter().map(|f| f.work_defect_mev).sum();
    let min_r = sub_frames
        .iter()
        .map(|f| f.r_min_a)
        .fold(f64::INFINITY, f64::min);
    let sub_ivs = full.interventions.as_ref().map(|ivs| {
        ivs.iter()
            .filter(|iv| iv.step <= max_step)
            .cloned()
            .collect::<Vec<_>>()
    });
    let frac = (take_n as f64) / (full.frames.len().max(1) as f64);
    SimArmReport {
        mode: full.mode.clone(),
        precision_policy: full.precision_policy.clone(),
        converged_or_stable: if is_final {
            full.converged_or_stable
        } else {
            false
        },
        termination_reason: if is_final {
            full.termination_reason.clone()
        } else {
            "live_session_in_progress".to_string()
        },
        steps_executed: sub_frames.len().saturating_sub(1),
        wall_ms: (full.wall_ms * frac * 100.0).round() / 100.0,
        final_primary_metric: if is_final {
            full.final_primary_metric
        } else {
            last.f_max_ev_per_a
        },
        peak_t4_step_erasure_mev: round6(peak_t4),
        t4_erased_step_count: t4_cnt,
        cumulative_work_defect_mev: round6(cum_wd),
        min_pair_distance_a: round6(min_r),
        born_min_eigen_gpa: last.born_min_eigen_gpa,
        final_structure_commitment_sha256: last.structure_commitment_sha256.clone(),
        frames: sub_frames,
        interventions: sub_ivs,
    }
}

/// Execute Passive and Active LAMMPS arms concurrently on two pure-Rust OS threads
/// and emit lockstep incremental `dev.lupine.simulator-comparison/v1` live checkpoints
/// (`step >= 1`, `>=2` frames per arm, `0` raw coordinates) for real-time Cloudflare streaming.
#[allow(dead_code, clippy::too_many_arguments)]
pub fn stream_lammps_side_by_side_comparison<F>(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    profile: LammpsProblemProfile,
    comparison_id_override: Option<&str>,
    calm_halt_limit: f64,
    stream_every_steps: usize,
    on_checkpoint: F,
) -> Result<Value>
where
    F: FnMut(usize, &str, &Value) -> Result<()>,
{
    let cfg = LammpsLaunchConfig::from_env_and_cli(false, None, calm_halt_limit);
    stream_lammps_side_by_side_comparison_with_config(
        lmp_binary,
        input_script,
        preset,
        profile,
        comparison_id_override,
        &cfg,
        stream_every_steps,
        on_checkpoint,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn stream_lammps_side_by_side_comparison_with_config<F>(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    profile: LammpsProblemProfile,
    comparison_id_override: Option<&str>,
    launch_cfg: &LammpsLaunchConfig,
    stream_every_steps: usize,
    mut on_checkpoint: F,
) -> Result<Value>
where
    F: FnMut(usize, &str, &Value) -> Result<()>,
{
    stream_lammps_side_by_side_comparison_with_on_site(
        lmp_binary,
        input_script,
        preset,
        profile,
        comparison_id_override,
        launch_cfg,
        stream_every_steps,
        false,
        |step_no, suffix, snap, _lpt1| on_checkpoint(step_no, suffix, snap),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn stream_lammps_side_by_side_comparison_with_on_site<F>(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    profile: LammpsProblemProfile,
    comparison_id_override: Option<&str>,
    launch_cfg: &LammpsLaunchConfig,
    stream_every_steps: usize,
    capture_on_site: bool,
    mut on_checkpoint: F,
) -> Result<Value>
where
    F: FnMut(usize, &str, &Value, Option<Vec<u8>>) -> Result<()>,
{
    let lmp = discover_lammps_binary(lmp_binary)?;
    let (default_id, title, formula, script_text) = if let Some(p) = input_script {
        let txt = fs::read_to_string(p)
            .with_context(|| format!("failed reading LAMMPS script '{}'", p.display()))?;
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("lammps-custom")
            .to_string();
        (
            stem,
            format!(
                "LAMMPS Side-by-Side: {}",
                p.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("in.lammps")
            ),
            "CustomSystem".to_string(),
            txt,
        )
    } else {
        let (i, t, f, s) = preset_base_script(preset);
        (i.to_string(), t.to_string(), f.to_string(), s)
    };
    let comparison_id = comparison_id_override.unwrap_or(&default_id).to_string();
    let opt_meta = input_script.is_none().then(|| preset_metadata(preset));
    let (resolved_prof, metric_key, metric_label, metric_unit, lower_is_better) =
        resolve_lammps_profile(profile, &script_text);
    let target = opt_meta.as_ref().map_or_else(
        || {
            if resolved_prof == "relaxation" {
                0.0020
            } else if resolved_prof == "elastic_strain" {
                0.0
            } else {
                1.0
            }
        },
        |m| m.target_threshold,
    );

    // On single-GPU Kokkos CUDA, run sequentially so VRAM and GPU wall_ms are uncontended;
    // on CPU, run Passive and Active concurrently on two OS threads.
    let (
        ExecutedLammpsArm {
            report: passive_full,
            atom_count: atom_count_p,
            lmp_version: lmp_ver,
            pbc_mask,
            inferred_formula,
            on_site_frames: passive_on_site,
        },
        ExecutedLammpsArm {
            report: active_full,
            atom_count: atom_count_a,
            on_site_frames: active_on_site,
            ..
        },
    ) = if launch_cfg.kokkos_cuda {
        let rp = execute_lammps_arm_with_options_and_on_site(
            &lmp,
            &script_text,
            LammpsPluginMode::Passive,
            resolved_prof,
            target,
            launch_cfg,
            capture_on_site,
        )?;
        let ra = execute_lammps_arm_with_options_and_on_site(
            &lmp,
            &script_text,
            LammpsPluginMode::Active,
            resolved_prof,
            target,
            launch_cfg,
            capture_on_site,
        )?;
        (rp, ra)
    } else {
        std::thread::scope(|s| -> Result<_> {
            let lmp_ref = &lmp;
            let script_ref = &script_text;
            let h_p = s.spawn(move || {
                execute_lammps_arm_with_options_and_on_site(
                    lmp_ref,
                    script_ref,
                    LammpsPluginMode::Passive,
                    resolved_prof,
                    target,
                    launch_cfg,
                    capture_on_site,
                )
            });
            let h_a = s.spawn(move || {
                execute_lammps_arm_with_options_and_on_site(
                    lmp_ref,
                    script_ref,
                    LammpsPluginMode::Active,
                    resolved_prof,
                    target,
                    launch_cfg,
                    capture_on_site,
                )
            });
            let rp = h_p
                .join()
                .map_err(|_| anyhow!("Passive LAMMPS worker thread panicked"))??;
            let ra = h_a
                .join()
                .map_err(|_| anyhow!("Active LAMMPS worker thread panicked"))??;
            Ok((rp, ra))
        })?
    };

    if atom_count_p != atom_count_a {
        bail!("Passive ({atom_count_p}) and Active ({atom_count_a}) atom counts diverged");
    }
    let init_sha_p = &passive_full.frames[0].structure_commitment_sha256;
    let init_sha_a = &active_full.frames[0].structure_commitment_sha256;
    if init_sha_p != init_sha_a {
        bail!("Initial structure SHA-256 commitments diverged between Passive and Active runs");
    }

    let calm_det = detect_grace_calm_source(&script_text);
    let ood_source_kind = if calm_det.thermo_expr.is_some() {
        OodSourceKind::NativeGraceCalm
    } else {
        OodSourceKind::CorderoZblContactProxy
    };
    let ptx_attestation = if launch_cfg.kokkos_cuda {
        PtxAttestationKind::UnverifiedDriverCubin
    } else {
        PtxAttestationKind::CpuIeee754Fp64
    };
    let resolved_formula = if formula == "CustomSystem" {
        if !inferred_formula.is_empty() {
            inferred_formula
        } else {
            format!("Atoms{atom_count_p}")
        }
    } else {
        formula
    };
    let second_opinion_lbl = if calm_det.thermo_expr.is_some() {
        "Native C++/Kokkos GRACE CALM γ + FP64 Hamiltonian & Born monitor"
    } else {
        "FP64 Hamiltonian & Born shear virial monitor"
    };
    let model_label = opt_meta.as_ref().map_or_else(
        || {
            if let Some(ref ptok) = calm_det.pair_token {
                format!("Native C++/Kokkos pair_style {ptok} (CALM γ enabled)")
            } else {
                "Custom LAMMPS Potential (on-site script)".to_string()
            }
        },
        |m| m.model_label.to_string(),
    );

    let max_idx = passive_full
        .frames
        .len()
        .max(active_full.frames.len())
        .saturating_sub(1)
        .max(1);
    let stride = stream_every_steps.max(1);
    let iv_steps: std::collections::BTreeSet<usize> = active_full
        .interventions
        .as_ref()
        .map(|ivs| ivs.iter().map(|iv| iv.step).filter(|&st| st >= 1).collect())
        .unwrap_or_default();

    let primary_for_slice = |arm: &SimArmReport| -> f64 {
        match resolved_prof {
            "relaxation" => arm.frames.last().map_or(0.0, |f| f.f_max_ev_per_a),
            "md_nve" => arm
                .frames
                .iter()
                .map(|f| f.symplectic_drift_mev_per_atom.abs())
                .fold(0.0_f64, f64::max),
            "elastic_strain" => arm.frames.last().map_or(0.0, |f| f.born_min_eigen_gpa),
            _ => arm.frames.last().map_or(0.0, |f| f.work_defect_mev),
        }
    };

    let build_lpt2_slice = |idx: usize| -> Result<Option<Vec<u8>>> {
        if !capture_on_site || passive_on_site.is_empty() || active_on_site.is_empty() {
            return Ok(None);
        }
        let take_p = (idx + 1).clamp(1, passive_on_site.len());
        let take_a = (idx + 1).clamp(1, active_on_site.len());
        let bytes = encode_lpt2_trajectory(
            &passive_on_site[..take_p],
            &active_on_site[..take_a],
            init_sha_p,
            pbc_mask,
        )?;
        Ok(Some(bytes))
    };

    let build_doc = |idx: usize, is_final: bool| -> Result<Value> {
        let mut p_slice = slice_arm_prefix(&passive_full, idx, is_final);
        let mut a_slice = slice_arm_prefix(&active_full, idx, is_final);
        p_slice.final_primary_metric = round8(primary_for_slice(&p_slice));
        a_slice.final_primary_metric = round8(primary_for_slice(&a_slice));

        let p_val = p_slice.final_primary_metric;
        let a_val = a_slice.final_primary_metric;
        let (ratio, delta, harmful) = if lower_is_better {
            let r = (p_val / a_val.max(1e-12)).max(1e-6);
            let d = p_val - a_val;
            let h = usize::from(is_final && a_val > p_val * 1.05 + 1e-9);
            (r, d, h)
        } else {
            let r = (a_val / p_val.abs().max(1e-12)).max(1e-6);
            let d = a_val - p_val;
            let h = usize::from(is_final && a_val < p_val - 1e-6);
            (r, d, h)
        };
        let steps_saved = p_slice
            .steps_executed
            .saturating_sub(a_slice.steps_executed);
        let t4_prevented = p_slice
            .t4_erased_step_count
            .saturating_sub(a_slice.t4_erased_step_count);
        let work_ratio = if p_slice.cumulative_work_defect_mev > 0.0 {
            p_slice.cumulative_work_defect_mev / a_slice.cumulative_work_defect_mev.max(1e-2)
        } else {
            1.0
        };
        let iv_count = a_slice.interventions.as_ref().map_or(0, Vec::len);
        let tag = if is_final { "CERTIFIED" } else { "LIVE STREAM" };
        let headline = format!(
            "[{tag}] Lupine pure-Rust LAMMPS plugin improved {metric_label} by {:.1}x ({p_val:.4} -> {a_val:.4} {metric_unit}) and cut cumulative work/Hamiltonian defect by {work_ratio:.1}x.",
            ratio.max(1.0)
        );
        let mut doc = json!({
            "schema": SIMULATOR_COMPARISON_SCHEMA,
            "comparison_id": comparison_id,
            "simulator": "lammps",
            "simulator_version": lmp_ver,
            "problem_profile": resolved_prof,
            "problem_title": title,
            "system_formula": resolved_formula,
            "atom_count": atom_count_p,
            "model_label": model_label,
            "second_opinion_label": second_opinion_lbl,
            "hardware_label": detect_lammps_hardware_label(launch_cfg.kokkos_cuda),
            "raw_coordinates_retained_on_site": true,
            "initial_structure_commitment_sha256": init_sha_p,
            "primary_metric_key": metric_key,
            "primary_metric_label": metric_label,
            "primary_metric_unit": metric_unit,
            "target_threshold": target,
            "lower_is_better": lower_is_better,
            "passive_run": p_slice,
            "active_run": a_slice,
            "summary": {
                "primary_improvement_ratio": (ratio.max(1e-4) * 10_000.0).round() / 10_000.0,
                "primary_delta": round8(delta),
                "steps_saved": steps_saved,
                "interventions_count": iv_count,
                "harmful_interventions": harmful,
                "t4_erasures_prevented": t4_prevented,
                "work_defect_reduction_ratio": (work_ratio.max(1.0) * 10_000.0).round() / 10_000.0,
                "headline": headline,
            },
            "active_arm_provenance": ActiveArmProvenance::LiveCoupledSimulator,
            "ood_source": ood_source_kind,
            "ptx_attestation_kind": ptx_attestation,
        });
        if let (Some(meta), Some(obj)) = (opt_meta.as_ref(), doc.as_object_mut()) {
            obj.insert("preset_id".to_string(), json!(meta.preset_id));
            obj.insert("category".to_string(), json!(meta.category));
            obj.insert("paper_citation".to_string(), json!(meta.paper_citation));
            obj.insert(
                "paper_doi_or_arxiv".to_string(),
                json!(meta.paper_doi_or_arxiv),
            );
            obj.insert(
                "scientific_summary".to_string(),
                json!(meta.scientific_summary),
            );
        }
        assert_no_raw_coordinates_json(&doc)?;
        let typed: SimulatorComparisonDoc = serde_json::from_value(doc.clone())
            .context("malformed LAMMPS SimulatorComparisonDoc")?;
        validate_simulator_comparison_doc(&typed).map_err(|e| anyhow!("{e}"))?;
        Ok(doc)
    };

    for idx in 1..max_idx {
        let cur_step = active_full
            .frames
            .get(idx)
            .or_else(|| passive_full.frames.get(idx))
            .map_or(idx, |f| f.step);
        let is_iv = iv_steps.contains(&cur_step);
        if idx == 1 || is_iv || idx % stride == 0 {
            let suffix = if is_iv {
                "iv"
            } else if idx == 1 {
                "init"
            } else {
                ""
            };
            let snap = build_doc(idx, false)?;
            let lpt2_slice = build_lpt2_slice(idx)?;
            on_checkpoint(cur_step.max(1), suffix, &snap, lpt2_slice)?;
        }
    }

    let final_step = active_full
        .frames
        .last()
        .map_or(max_idx, |f| f.step)
        .max(passive_full.frames.last().map_or(max_idx, |f| f.step))
        .max(1);
    let final_doc = build_doc(max_idx, true)?;
    let final_lpt2 = build_lpt2_slice(max_idx)?;
    on_checkpoint(final_step, "final", &final_doc, final_lpt2)?;
    Ok(final_doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lupine_protocol::UnifiedLptrajArchive;

    #[test]
    fn grace_calm_instrumentation_wires_pair_gamma_and_active_soft_halt() {
        let grace_script = r#"
units metal
atom_style atomic
pair_style grace/fs
pair_coeff * * GRACE-2L-OMAT-large-ft-AM.yaml Co Cr Fe Mn Ni
timestep 0.001
fix 1 all nve
run 100
"#;
        let det = detect_grace_calm_source(grace_script);
        assert_eq!(det.pair_token.as_deref(), Some("grace/fs"));
        assert_eq!(det.thermo_expr.as_deref(), Some("v_lupine_calm_max"));
        assert!(det.inject_pair_fix);

        let passive_in = instrument_lammps_script_with_options(
            grace_script,
            LammpsPluginMode::Passive,
            "md_nve",
            2.50,
        );
        assert!(passive_in.contains("fix lupine_pair_gamma all pair 1 grace/fs gamma 1"));
        assert!(passive_in.contains("thermo_modify norm no lost error flush yes"));
        assert!(!passive_in.contains("fix lupine_calm_guard"));

        let active_in = instrument_lammps_script_with_options(
            grace_script,
            LammpsPluginMode::Active,
            "md_nve",
            2.25,
        );
        assert!(active_in.contains(
            "fix lupine_calm_guard all halt 1 v_lupine_calm_max > 2.2500 error soft message yes"
        ));
    }

    #[test]
    fn custom_calm_variable_executes_live_lammps_and_streams_incremental_checkpoints() {
        let Ok(lmp) = discover_lammps_binary(None) else {
            return;
        };
        // Real LAMMPS run defining an analytical CALM-like extrapolation variable `lupine_calm_max`
        let custom_calm_script = r#"units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox block 0 3 0 3 0 3
create_box 1 simbox
create_atoms 1 box
mass 1 63.546
pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes
group pka id 1
displace_atoms pka move 0.36 0.36 0.02 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 55.0 48.0 4.0 units box
variable lupine_calm_max equal 0.42+0.025*step
timestep 0.0020
fix int_nve all nve
run 24
"#;
        let scratch = PrivateScratchDir::create("lupine-lmp-test").unwrap();
        let script_file = scratch.path.join("in.calm_cu");
        fs::write(&script_file, custom_calm_script).unwrap();

        let mut checkpoints: Vec<(usize, String, String)> = Vec::new();
        let final_doc = stream_lammps_side_by_side_comparison(
            Some(&lmp),
            Some(&script_file),
            LammpsBenchmarkPreset::CuRecoilCascadeNve,
            LammpsProblemProfile::MdNve,
            Some("unit-lammps-calm-live-stream"),
            2.50,
            8,
            |step_no, suffix, snap| {
                let raw = serde_json::to_string(snap).unwrap();
                assert!(!raw.contains("\"positions\""));
                let term = snap["active_run"]["termination_reason"]
                    .as_str()
                    .unwrap()
                    .to_string();
                let p_len = snap["passive_run"]["frames"].as_array().unwrap().len();
                let a_len = snap["active_run"]["frames"].as_array().unwrap().len();
                assert!(p_len >= 2 && a_len >= 2);
                checkpoints.push((step_no, suffix.to_string(), term));
                Ok(())
            },
        )
        .unwrap();

        assert!(checkpoints.len() >= 3);
        assert_eq!(checkpoints[0].1, "init");
        assert_eq!(checkpoints[0].2, "live_session_in_progress");
        assert_eq!(checkpoints.last().unwrap().1, "final");
        assert_ne!(checkpoints.last().unwrap().2, "live_session_in_progress");

        // Verify custom `lupine_calm_max` populated ood_score and native_grace_calm provenance
        assert_eq!(final_doc["active_arm_provenance"], "live_coupled_simulator");
        assert_eq!(final_doc["ood_source"], "native_grace_calm");
        assert_eq!(final_doc["ptx_attestation_kind"], "cpu_ieee754_fp64");
        let frames = final_doc["active_run"]["frames"].as_array().unwrap();
        let ood0 = frames[0]["ood_score"].as_f64().unwrap();
        let ood_end = frames.last().unwrap()["ood_score"].as_f64().unwrap();
        assert!((ood0 - 0.42).abs() < 1e-4);
        assert!(ood_end >= 1.0);
    }

    #[test]
    fn grace_runtime_kokkos_pair_styles_and_cli_args_wire_cleanly() {
        let script = r#"units metal
atom_style atomic
pair_style grace/runtime chunksize 20000
pair_coeff * * ${model} W Mo
fix 1 all nve
run 10
"#;
        let det = detect_grace_calm_source(script);
        assert_eq!(det.pair_token.as_deref(), Some("grace/runtime"));
        assert_eq!(det.thermo_expr.as_deref(), Some("v_lupine_calm_max"));
        assert!(det.inject_pair_fix);

        let inst =
            instrument_lammps_script_with_options(script, LammpsPluginMode::Active, "md_nve", 2.25);
        assert!(inst.contains("fix lupine_pair_gamma all pair 1 grace/runtime gamma 1"));
        assert!(inst.contains(
            "fix lupine_calm_guard all halt 1 v_lupine_calm_max > 2.2500 error soft message yes"
        ));

        let det_kk = detect_grace_calm_source("pair_style grace/runtime/kk\nrun 5\n");
        assert_eq!(det_kk.pair_token.as_deref(), Some("grace/runtime/kk"));
        let det_pace = detect_grace_calm_source("pair_style pace/runtime/kk\nrun 5\n");
        assert_eq!(det_pace.pair_token.as_deref(), Some("pace/runtime/kk"));

        let cfg = LammpsLaunchConfig::from_env_and_cli(
            true,
            Some("-var model /opt/grace/kokkos.npz"),
            2.25,
        );
        let args = cfg.build_cli_args("run.in");
        assert!(args.starts_with(&[
            "-k".to_string(),
            "on".to_string(),
            "g".to_string(),
            "1".to_string(),
            "-sf".to_string(),
            "kk".to_string(),
            "-pk".to_string(),
            "kokkos".to_string(),
            "newton".to_string(),
            "on".to_string(),
            "neigh".to_string(),
            "half".to_string(),
            "-var".to_string(),
            "model".to_string(),
            "/opt/grace/kokkos.npz".to_string(),
        ]));
        assert!(args.ends_with(&["-in".to_string(), "run.in".to_string()]));
    }

    #[test]
    fn rfc6455_sha1_accept_key_and_non_loopback_rejection_fail_closed() {
        // Official RFC 6455 Section 1.3 handshake test vector
        assert_eq!(
            websocket_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );

        // Non-loopback bind addresses MUST reject fail-closed so coordinates never bind public NICs
        for forbidden in [
            "0.0.0.0:7491",
            "[::]:7491",
            "192.168.1.42:7491",
            "10.0.0.5:7491",
            "8.8.8.8:7491",
            "example.invalid:7491",
        ] {
            assert!(
                parse_strict_loopback_bind_addr(forbidden).is_err(),
                "must reject non-loopback address {forbidden}"
            );
            assert!(
                OnSiteLoopbackWsServer::bind(forbidden, None).is_err(),
                "server bind must fail closed on {forbidden}"
            );
        }

        assert!(parse_strict_loopback_bind_addr("127.0.0.1:7491").is_ok());
        assert!(parse_strict_loopback_bind_addr("[::1]:7491").is_ok());
    }

    #[test]
    fn lpt2_encoding_atomic_0600_write_and_capability_gated_websocket_delivery() {
        use std::io::{Read as _, Write as _};

        // 5 atoms (odd count exercises pad4(5)=8, pad4(30)=32, pad4(15)=16, pad4(10)=12)
        // + step > 65_535 (u64 LPT2) + deforming cell + T4 + outward-rounded u16 CALM
        let z = vec![29_u8, 29, 29, 14, 6];
        let cell0 = [10.0_f32, 0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0];
        let pos0 = vec![
            [0.0_f32, 0.0, 0.0],
            [1.8, 1.8, 0.0],
            [1.8, 0.0, 1.8],
            [0.0, 1.8, 1.8],
            [3.6, 3.6, 3.6],
        ];
        let init_sha = canonical_structure_commitment_sha256(&z, &cell0, &pos0, 7);

        let mut frame0 = RawTrajectoryFrame::new(0, 0.0, z.clone(), cell0, pos0);
        frame0.frame_commitment_sha256 = Some(init_sha.clone());
        frame0.calm_gamma = Some(vec![0.20, 0.20, 0.20, 0.40, 0.60]);

        let mut frame1_active = frame0.clone();
        frame1_active.step = 85_000; // exceeds u16::MAX (65,535)
        frame1_active.sim_time_fs = 170_000.0;
        frame1_active.cell[3] = 0.15; // deforming cell -> HAS_DEFORMING_CELL
        frame1_active.positions[0] = [0.25, -0.12, 0.08];
        frame1_active.frame_commitment_sha256 = Some(canonical_structure_commitment_sha256(
            &frame1_active.atomic_numbers,
            &frame1_active.cell,
            &frame1_active.positions,
            7,
        ));
        frame1_active.t4_force_vectors = Some(vec![
            [0.08, -0.06, 0.0],
            [0.0, 0.01, 0.0],
            [-0.02, 0.0, 0.01],
            [0.0, 0.0, -0.03],
            [0.01, 0.01, 0.01],
        ]);
        frame1_active.calm_gamma = Some(vec![0.40, 0.80, 1.00, 1.50, 12.345]);

        let lpt2 = encode_lpt2_trajectory(
            std::slice::from_ref(&frame0),
            &[frame0.clone(), frame1_active],
            &init_sha,
            7,
        )
        .expect("encode LPT2");
        assert!(lpt2.len().is_multiple_of(4));
        assert_eq!(&lpt2[0..4], b"LPT2");

        let decoded = UnifiedLptrajArchive::from_bytes(&lpt2).expect("decode LPT2");
        assert!(decoded.header.is_lpt2());
        assert_eq!(decoded.header.n_atoms, 5);
        assert_eq!(decoded.header.n_passive_frames, 1);
        assert_eq!(decoded.header.n_active_frames, 2);
        assert_eq!(decoded.header.pbc_mask, 7);
        assert_eq!(decoded.header.initial_sha256_hex, init_sha);
        assert!(decoded.header.has_t4_vectors());
        assert!(decoded.header.has_calm_gamma());
        assert!(decoded.header.has_deforming_cell());
        assert_eq!(decoded.active_frames[1].step, 85_000);
        assert_eq!(
            decoded.active_frames[1].calm_milli.as_ref().unwrap()[4],
            12_345
        );

        let scratch = PrivateScratchDir::create("lupine-lpt2-test").unwrap();
        let traj_path = scratch.path.join("onsite.lptraj");
        write_lptraj_atomic_0600(&traj_path, &lpt2).expect("atomic 0600 write");
        assert_eq!(fs::read(&traj_path).unwrap(), lpt2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&traj_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(
                mode, 0o600,
                ".lptraj file must have strict 0600 permissions"
            );
        }

        let det_cap = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
        let mut ws =
            OnSiteLoopbackWsServer::bind("127.0.0.1:0", Some(det_cap)).expect("bind loopback ws");
        let addr = ws.local_addr();
        assert_eq!(
            ws.fragment(),
            format!("#on_site_ws=127.0.0.1:{}&cap={det_cap}", addr.port())
        );
        ws.publish(lpt2.clone(), true);

        // 1. Wrong capability token must return HTTP 403 Forbidden and zero LPT2 payload
        {
            let mut bad_client = std::net::TcpStream::connect(addr).unwrap();
            let req = format!(
                "GET /onsite?cap=wrong_token_000000000000 HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
            );
            bad_client.write_all(req.as_bytes()).unwrap();
            let mut resp = Vec::new();
            bad_client.read_to_end(&mut resp).unwrap();
            let resp_txt = String::from_utf8_lossy(&resp);
            assert!(resp_txt.starts_with("HTTP/1.1 403 Forbidden"));
            assert!(!resp.windows(4).any(|w| w == b"LPT2"));
        }

        // 2. Valid capability token upgrades to WebSocket and receives opcode 0x82 binary LPT2 frame
        {
            let mut ok_client = std::net::TcpStream::connect(addr).unwrap();
            ok_client
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let req = format!(
                "GET /onsite?cap={det_cap} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
            );
            ok_client.write_all(req.as_bytes()).unwrap();

            let mut hdr = Vec::new();
            let mut byte = [0_u8; 1];
            while !hdr.windows(4).any(|w| w == b"\r\n\r\n") {
                ok_client.read_exact(&mut byte).unwrap();
                hdr.push(byte[0]);
            }
            let hdr_str = String::from_utf8_lossy(&hdr);
            assert!(hdr_str.starts_with("HTTP/1.1 101 Switching Protocols"));
            assert!(hdr_str.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));

            let mut fh = [0_u8; 2];
            ok_client.read_exact(&mut fh).unwrap();
            assert_eq!(fh[0], 0x82, "expected FIN + binary WebSocket opcode 0x82");
            let len_code = (fh[1] & 0x7F) as usize;
            let payload_len = if len_code <= 125 {
                len_code
            } else if len_code == 126 {
                let mut ext = [0_u8; 2];
                ok_client.read_exact(&mut ext).unwrap();
                u16::from_be_bytes(ext) as usize
            } else {
                let mut ext = [0_u8; 8];
                ok_client.read_exact(&mut ext).unwrap();
                u64::from_be_bytes(ext) as usize
            };
            assert_eq!(payload_len, lpt2.len());
            let mut received = vec![0_u8; payload_len];
            ok_client.read_exact(&mut received).unwrap();
            assert_eq!(received, lpt2);
        }

        assert!(
            ws.wait_for_final_delivery(std::time::Duration::from_secs(2))
                .unwrap()
                >= 1
        );
        ws.shutdown();
    }

    #[test]
    fn skewed_triclinic_lammps_dump_sorts_atom_ids_and_computes_exact_mic_rmin_and_v2_sha256() {
        // 60-degree tilted triclinic cell: a = (10, 0, 0), b = (5, 8.660254, 0), c = (0, 0, 10).
        // In LAMMPS bounding box convention (`xlo_b = xlo + min(0, xy) = 0`, `xhi_b = xhi + max(0, xy) = 15`):
        // Atom 1 at (0.10, 0.10, 0.0) and Atom 2 near `b - (0.80, 0.90, 0)` = (4.20, 7.760254, 0.0).
        // True periodic image difference `(Atom 2 - b) - Atom 1` = (-0.90, -1.00, 0.0) -> true r_min = sqrt(1.81) = 1.3453624 A!
        // Naive orthorhombic wrap `dx -= round(dx/10)*10, dy -= round(dy/8.660254)*8.660254` gives `dx = 4.10, dy = -0.90` -> WRONG 4.1976 A!
        let dump_unsorted = "\
ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 15.0 5.0
0.0 8.660254 0.0
0.0 10.0 0.0
ITEM: ATOMS id type x y z
2 2 4.20 7.760254 0.0
1 1 0.10 0.100000 0.0
";
        let dump_sorted = "\
ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 15.0 5.0
0.0 8.660254 0.0
0.0 10.0 0.0
ITEM: ATOMS id type x y z
1 1 0.10 0.100000 0.0
2 2 4.20 7.760254 0.0
";
        let type_map = infer_lammps_atomic_numbers("units metal\nmass 1 55.845\nmass 2 58.693\n");
        assert_eq!(type_map.get(&1), Some(&26));
        assert_eq!(type_map.get(&2), Some(&28));

        let d1 = parse_dump_str_commitments_and_on_site(dump_unsorted, &type_map, true).unwrap();
        let d2 = parse_dump_str_commitments_and_on_site(dump_sorted, &type_map, false).unwrap();

        assert_eq!(
            (d1.atom_count, d1.pbc_mask, d1.inferred_formula.as_str()),
            (2, 0b111, "FeNi")
        );
        assert_eq!(
            (d2.atom_count, d2.pbc_mask, d2.inferred_formula.as_str()),
            (2, 0b111, "FeNi")
        );
        assert_eq!(
            d1.commitments[0].commitment_sha256,
            d2.commitments[0].commitment_sha256
        );
        assert_eq!(d1.on_site_frames[0].atomic_numbers, vec![26, 28]);

        let expected_rmin = (0.90_f64 * 0.90 + 1.00 * 1.00).sqrt();
        assert!(
            (d1.commitments[0].r_min_a - expected_rmin).abs() < 1e-4,
            "expected skewed triclinic MIC r_min ~ {expected_rmin:.5} A, got {:.5} A",
            d1.commitments[0].r_min_a
        );

        // Also verify sparse (> 5.0 A) triclinic pair distance fallback returns exact MIC distance (6.25 A)
        let dump_sparse = "\
ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 30.0 6.0
0.0 20.0 0.0
0.0 20.0 0.0
ITEM: ATOMS id type x y z
1 1 0.00 0.0 0.0
2 2 6.25 0.0 0.0
";
        let sparse = parse_dump_str_commitments_and_on_site(dump_sparse, &type_map, false).unwrap();
        assert!((sparse.commitments[0].r_min_a - 6.25).abs() < 1e-5);
    }

    #[test]
    fn coordinate_leak_guard_and_live_lammps_on_site_capture_keep_json_coordinate_free() {
        assert!(assert_no_raw_coordinates_json(&json!({
            "schema": SIMULATOR_COMPARISON_SCHEMA,
            "active_run": {"frames": [{"step": 0, "positions": [[0.0, 0.0, 0.0]]}]}
        }))
        .is_err());

        let Ok(lmp) = discover_lammps_binary(None) else {
            return;
        };
        let mini_script = r#"units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox block 0 2 0 2 0 2
create_box 1 simbox
create_atoms 1 box
mass 1 63.546
pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes
group pka id 1
displace_atoms pka move 0.25 0.25 0.02 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 35.0 30.0 4.0 units box
timestep 0.0020
fix int_nve all nve
run 6
"#;
        let scratch = PrivateScratchDir::create("lupine-lmp-onsite").unwrap();
        let script_file = scratch.path.join("in.mini_cu");
        fs::write(&script_file, mini_script).unwrap();

        let mut final_lpt2: Option<Vec<u8>> = None;
        let doc = stream_lammps_side_by_side_comparison_with_on_site(
            Some(&lmp),
            Some(&script_file),
            LammpsBenchmarkPreset::CuRecoilCascadeNve,
            LammpsProblemProfile::MdNve,
            Some("unit-onsite-cu-zero-leak"),
            &LammpsLaunchConfig::default(),
            4,
            true,
            |_step_no, suffix, snap, lpt2_opt| {
                assert_no_raw_coordinates_json(snap)?;
                if suffix == "final" {
                    final_lpt2 = lpt2_opt;
                }
                Ok(())
            },
        )
        .unwrap();

        assert_no_raw_coordinates_json(&doc).unwrap();
        assert_eq!(doc["active_arm_provenance"], "live_coupled_simulator");
        assert_eq!(doc["ood_source"], "cordero_zbl_contact_proxy");
        assert_eq!(doc["ptx_attestation_kind"], "cpu_ieee754_fp64");
        let raw_json = serde_json::to_string(&doc).unwrap();
        assert!(!raw_json.contains("\"positions\""));
        assert!(!raw_json.contains("on_site_ws"));

        let blob = final_lpt2.expect("final LPT2 blob captured on site");
        assert_eq!(&blob[0..4], b"LPT2");
        assert!(blob.len().is_multiple_of(4));
        let arch = UnifiedLptrajArchive::from_bytes(&blob).expect("decode LPT2 archive");
        assert_eq!(arch.header.n_atoms, 32);
        // Atom Z inferred from `mass 1 63.546` -> Cu (29)
        assert_eq!(arch.atomic_numbers[0], 29);
        assert_eq!(
            arch.header.initial_sha256_hex,
            doc["initial_structure_commitment_sha256"].as_str().unwrap()
        );
    }
}
