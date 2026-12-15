//! JA3/JA4 TLS fingerprint camouflage (port of `util/h2client/client_ja.py`).
//!
//! Builds a Chrome-like TLS 1.3 ClientHello with a fixed cipher/extension/group
//! order and completes the TLS 1.3 handshake manually over a blocking socket so
//! the HTTP/2 layer can be driven over the resulting record encryption layer.
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{self, EphemeralPrivateKey, UnparsedPublicKey};
use ring::digest;
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use std::io::{Read, Write};
use std::net::TcpStream;

pub const TARGET_JA3_FULL: &str = "771,4865-4866-4867-49195-49199-49196-49200-52393-52392-49161-49171-49162-49172-156-157-47-53-10,0-23-65281-10-11-35-16-13-51-45-43-21,29-23-24,0";
pub const TARGET_JA3: &str = "c88e49469ef95bb8d35733505283cbd0";
pub const TARGET_JA4: &str = "t13d1812h2_e8a523a41297_ef7df7f74e48";
pub const TARGET_JA4_R: &str = "t13d1812h2_000a,002f,0035,009c,009d,1301,1302,1303,c009,c00a,c013,c014,c02b,c02c,c02f,c030,cca8,cca9_000a,000b,000d,0015,0017,0023,002b,002d,0033,ff01_0403,0804,0401,0503,0805,0501,0806,0601,0201";

const RECORD_VERSION: u16 = 0x0301;
const LEGACY_VERSION: u16 = 0x0303;
const SESSION_ID_LEN: usize = 32;
const TARGET_RECORD_PAYLOAD_LEN: usize = 512;

const CIPHERS: [u16; 18] = [
    0x1301, 0x1302, 0x1303, 0xC02B, 0xC02F, 0xC02C, 0xC030, 0xCCA9, 0xCCA8, 0xC009, 0xC013,
    0xC00A, 0xC014, 0x009C, 0x009D, 0x002F, 0x0035, 0x000A,
];
const EXTENSION_ORDER: [u16; 12] = [
    0, 23, 65281, 10, 11, 35, 16, 13, 51, 45, 43, 21,
];
const SUPPORTED_GROUPS: [u16; 3] = [29, 23, 24];
const EC_POINT_FORMATS: [u8; 1] = [0];
const SIGNATURE_ALGORITHMS: [u16; 9] = [
    0x0403, 0x0804, 0x0401, 0x0503, 0x0805, 0x0501, 0x0806, 0x0601, 0x0201,
];
const SUPPORTED_VERSIONS: [u16; 4] = [0x0304, 0x0303, 0x0302, 0x0301];
const PSK_KEY_EXCHANGE_MODES: [u8; 1] = [1];
const ALPN_PROTOCOLS: [&[u8]; 2] = [b"h2", b"http/1.1"];
const KEY_SHARE_GROUP: u16 = 29;

/// ClientHello profile matching the fixed Chrome fingerprint captured from Bilibili.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientHelloProfile {
    pub record_version: u16,
    pub legacy_version: u16,
    pub session_id_len: usize,
    pub target_record_payload_len: usize,
    pub key_share_group: u16,
}

impl Default for ClientHelloProfile {
    /// Returns the default Chrome-like TLS 1.3 ClientHello profile.
    fn default() -> Self {
        Self {
            record_version: RECORD_VERSION,
            legacy_version: LEGACY_VERSION,
            session_id_len: SESSION_ID_LEN,
            target_record_payload_len: TARGET_RECORD_PAYLOAD_LEN,
            key_share_group: KEY_SHARE_GROUP,
        }
    }
}

/// Generated ClientHello record plus the handshake transcript bytes and key.
pub struct BuiltClientHello {
    pub record: Vec<u8>,
    pub handshake: Vec<u8>,
    pub private_key: EphemeralPrivateKey,
    pub profile: ClientHelloProfile,
    pub sni: String,
    pub padding_len: usize,
}

/// Parsed JA3/JA4 fingerprint strings for a ClientHello record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprints {
    pub ja3_full: String,
    pub ja3: String,
    pub ja4: String,
    pub ja4_r: String,
}

/// Verification result comparing generated fingerprints against the targets.
#[derive(Debug, Clone)]
pub struct JaMatch {
    pub fingerprints: Fingerprints,
    pub expected: [(&'static str, String); 4],
    pub padding_len: usize,
}

impl JaMatch {
    /// Returns whether every fingerprint field equals its expected value.
    pub fn ok(&self) -> bool {
        self.fingerprints.ja3_full == self.expected[0].1
            && self.fingerprints.ja3 == self.expected[1].1
            && self.fingerprints.ja4 == self.expected[2].1
            && self.fingerprints.ja4_r == self.expected[3].1
    }
}

/// Appends a big-endian u16 to `out`.
fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
}

/// Appends a big-endian u24 to `out`.
fn push_u24(out: &mut Vec<u8>, value: usize) {
    out.push((value >> 16) as u8);
    out.push((value >> 8) as u8);
    out.push(value as u8);
}

/// Encodes a length-prefixed byte vector (`u8` length).
fn vec_u8(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() > 255 {
        return Err("u8 vector is too long".into());
    }
    let mut out = Vec::with_capacity(data.len() + 1);
    out.push(data.len() as u8);
    out.extend_from_slice(data);
    Ok(out)
}

/// Encodes a length-prefixed byte vector (`u16` length).
fn vec_u16(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() > u16::MAX as usize {
        return Err("u16 vector is too long".into());
    }
    let mut out = Vec::with_capacity(data.len() + 2);
    push_u16(&mut out, data.len() as u16);
    out.extend_from_slice(data);
    Ok(out)
}

/// Builds the body of one TLS extension for the fixed Chrome profile.
fn build_extension_body(
    ext_type: u16,
    sni: &str,
    profile: &ClientHelloProfile,
    key_share_public: &[u8],
    padding_len: usize,
) -> Result<Vec<u8>, String> {
    match ext_type {
        0 => {
            let mut name = vec![0u8];
            name.extend_from_slice(&vec_u16(sni.as_bytes())?);
            vec_u16(&name)
        }
        23 => Ok(Vec::new()),
        65281 => Ok(vec![0]),
        10 => {
            let mut body = Vec::new();
            for group in SUPPORTED_GROUPS {
                push_u16(&mut body, group);
            }
            vec_u16(&body)
        }
        11 => vec_u8(&EC_POINT_FORMATS),
        35 => Ok(Vec::new()),
        16 => {
            let mut body = Vec::new();
            for proto in ALPN_PROTOCOLS {
                body.extend_from_slice(&vec_u8(proto)?);
            }
            vec_u16(&body)
        }
        13 => {
            let mut body = Vec::new();
            for alg in SIGNATURE_ALGORITHMS {
                push_u16(&mut body, alg);
            }
            vec_u16(&body)
        }
        51 => {
            let mut key_share = Vec::new();
            push_u16(&mut key_share, profile.key_share_group);
            key_share.extend_from_slice(&vec_u16(key_share_public)?);
            vec_u16(&key_share)
        }
        45 => vec_u8(&PSK_KEY_EXCHANGE_MODES),
        43 => {
            let mut body = Vec::new();
            for version in SUPPORTED_VERSIONS {
                push_u16(&mut body, version);
            }
            vec_u8(&body)
        }
        21 => Ok(vec![0u8; padding_len]),
        _ => Err(format!("unsupported extension type: {ext_type}")),
    }
}

/// Builds the concatenated extensions block in fingerprint order.
fn build_extensions(
    sni: &str,
    profile: &ClientHelloProfile,
    key_share_public: &[u8],
    padding_len: usize,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for ext_type in EXTENSION_ORDER {
        let body = build_extension_body(
            ext_type,
            sni,
            profile,
            key_share_public,
            padding_len,
        )?;
        push_u16(&mut out, ext_type);
        out.extend_from_slice(&vec_u16(&body)?);
    }
    Ok(out)
}

/// Builds a padded ClientHello record with the target JA3/JA4 fingerprint.
pub fn build_client_hello(
    sni: &str,
    profile: &ClientHelloProfile,
) -> Result<BuiltClientHello, String> {
    let rng = SystemRandom::new();
    let private_key = EphemeralPrivateKey::generate(&agreement::X25519, &rng)
        .map_err(|_| "failed to generate X25519 key".to_string())?;
    let public_key = private_key
        .compute_public_key()
        .map_err(|_| "failed to compute X25519 public key".to_string())?
        .as_ref()
        .to_vec();

    let mut random_bytes = [0u8; 32];
    rng.fill(&mut random_bytes)
        .map_err(|_| "failed to generate client random".to_string())?;
    let mut session_id = vec![0u8; profile.session_id_len];
    rng.fill(&mut session_id)
        .map_err(|_| "failed to generate session id".to_string())?;

    // Assembles a ClientHello body with the requested padding extension size.
    let build_body = |padding_len: usize| -> Result<Vec<u8>, String> {
        let extensions = build_extensions(sni, profile, &public_key, padding_len)?;
        let mut ciphers = Vec::new();
        for cipher in CIPHERS {
            push_u16(&mut ciphers, cipher);
        }
        let mut body = Vec::new();
        push_u16(&mut body, profile.legacy_version);
        body.extend_from_slice(&random_bytes);
        body.extend_from_slice(&vec_u8(&session_id)?);
        body.extend_from_slice(&vec_u16(&ciphers)?);
        body.extend_from_slice(&vec_u8(&[0])?);
        body.extend_from_slice(&vec_u16(&extensions)?);
        Ok(body)
    };

    let body_without_padding = build_body(0)?;
    let handshake_without_padding_len = 4 + body_without_padding.len();
    if handshake_without_padding_len > profile.target_record_payload_len {
        return Err(
            "ClientHello is already larger than the target record length; reduce SNI length or increase target_record_payload_len"
                .into(),
        );
    }
    let padding_len = profile.target_record_payload_len - handshake_without_padding_len;

    let body = build_body(padding_len)?;
    let mut handshake = Vec::with_capacity(4 + body.len());
    handshake.push(1);
    push_u24(&mut handshake, body.len());
    handshake.extend_from_slice(&body);

    let mut record = Vec::with_capacity(5 + handshake.len());
    record.push(0x16);
    push_u16(&mut record, profile.record_version);
    record.extend_from_slice(&vec_u16(&handshake)?);

    Ok(BuiltClientHello {
        record,
        handshake,
        private_key,
        profile: *profile,
        sni: sni.to_string(),
        padding_len,
    })
}

/// Reads a big-endian u16 from `data` at `pos`, advancing `pos`.
fn take_u16(data: &[u8], pos: &mut usize) -> Result<u16, String> {
    if *pos + 2 > data.len() {
        return Err("truncated u16".into());
    }
    let value = u16::from_be_bytes([data[*pos], data[*pos + 1]]);
    *pos += 2;
    Ok(value)
}

/// Parsed ClientHello fields needed to compute JA3/JA4 fingerprints.
struct ParsedClientHello {
    legacy_version: u16,
    ciphers: Vec<u16>,
    extensions: Vec<u16>,
    supported_groups: Vec<u16>,
    ec_point_formats: Vec<u8>,
    signature_algorithms: Vec<u16>,
    supported_versions: Vec<u16>,
    alpn_protocols: Vec<String>,
    sni: String,
}

/// Parses one TLS ClientHello handshake record into fingerprint fields.
fn parse_client_hello_record(record: &[u8]) -> Result<ParsedClientHello, String> {
    if record.len() < 5 {
        return Err("TLS record is too short".into());
    }
    if record[0] != 22 {
        return Err(format!(
            "expected handshake record, got content type {}",
            record[0]
        ));
    }
    let record_len = u16::from_be_bytes([record[3], record[4]]) as usize;
    if record.len() < 5 + record_len {
        return Err("TLS record is truncated".into());
    }
    let handshake = &record[5..5 + record_len];
    if handshake.len() < 4 || handshake[0] != 1 {
        return Err("expected ClientHello handshake".into());
    }
    let handshake_len =
        ((handshake[1] as usize) << 16) | ((handshake[2] as usize) << 8) | handshake[3] as usize;
    let body = &handshake[4..4 + handshake_len];

    let mut pos = 0usize;
    let legacy_version = take_u16(body, &mut pos)?;
    pos += 32;
    if pos >= body.len() {
        return Err("truncated session id".into());
    }
    let session_id_len = body[pos] as usize;
    pos += 1 + session_id_len;

    let cipher_len = take_u16(body, &mut pos)? as usize;
    if pos + cipher_len > body.len() {
        return Err("truncated cipher list".into());
    }
    let mut ciphers = Vec::new();
    for chunk in body[pos..pos + cipher_len].chunks_exact(2) {
        ciphers.push(u16::from_be_bytes([chunk[0], chunk[1]]));
    }
    pos += cipher_len;

    if pos >= body.len() {
        return Err("truncated compression methods".into());
    }
    let compression_len = body[pos] as usize;
    pos += 1 + compression_len;

    let ext_len = take_u16(body, &mut pos)? as usize;
    let ext_end = (pos + ext_len).min(body.len());
    let mut extensions = Vec::new();
    let mut supported_groups = Vec::new();
    let mut ec_point_formats = Vec::new();
    let mut signature_algorithms = Vec::new();
    let mut supported_versions = Vec::new();
    let mut alpn_protocols = Vec::new();
    let mut sni = String::new();

    while pos + 4 <= ext_end {
        let ext_type = u16::from_be_bytes([body[pos], body[pos + 1]]);
        let ext_body_len = u16::from_be_bytes([body[pos + 2], body[pos + 3]]) as usize;
        let ext_body_start = pos + 4;
        let ext_body_end = (ext_body_start + ext_body_len).min(body.len());
        let ext_body = &body[ext_body_start..ext_body_end];
        extensions.push(ext_type);
        match ext_type {
            0 if ext_body.len() >= 5 => {
                let names_len = u16::from_be_bytes([ext_body[0], ext_body[1]]) as usize;
                let names = &ext_body[2..(2 + names_len).min(ext_body.len())];
                if names.len() >= 3 && names[0] == 0 {
                    let name_len = u16::from_be_bytes([names[1], names[2]]) as usize;
                    let end = (3 + name_len).min(names.len());
                    sni = String::from_utf8_lossy(&names[3..end]).to_string();
                }
            }
            10 if ext_body.len() >= 2 => {
                let group_len = u16::from_be_bytes([ext_body[0], ext_body[1]]) as usize;
                for chunk in ext_body[2..(2 + group_len).min(ext_body.len())].chunks_exact(2) {
                    supported_groups.push(u16::from_be_bytes([chunk[0], chunk[1]]));
                }
            }
            11 if !ext_body.is_empty() => {
                let len = ext_body[0] as usize;
                ec_point_formats = ext_body[1..(1 + len).min(ext_body.len())].to_vec();
            }
            13 if ext_body.len() >= 2 => {
                let sig_len = u16::from_be_bytes([ext_body[0], ext_body[1]]) as usize;
                for chunk in ext_body[2..(2 + sig_len).min(ext_body.len())].chunks_exact(2) {
                    signature_algorithms.push(u16::from_be_bytes([chunk[0], chunk[1]]));
                }
            }
            16 if ext_body.len() >= 2 => {
                let names_len = u16::from_be_bytes([ext_body[0], ext_body[1]]) as usize;
                let mut p = 2usize;
                let end = (2 + names_len).min(ext_body.len());
                while p < end {
                    let name_len = ext_body[p] as usize;
                    p += 1;
                    let proto_end = (p + name_len).min(ext_body.len());
                    alpn_protocols
                        .push(String::from_utf8_lossy(&ext_body[p..proto_end]).to_string());
                    p = proto_end;
                }
            }
            43 if !ext_body.is_empty() => {
                let version_len = ext_body[0] as usize;
                for chunk in ext_body[1..(1 + version_len).min(ext_body.len())].chunks_exact(2) {
                    supported_versions.push(u16::from_be_bytes([chunk[0], chunk[1]]));
                }
            }
            21 => {}
            _ => {}
        }
        pos = ext_body_start + ext_body_len;
    }

    Ok(ParsedClientHello {
        legacy_version,
        ciphers,
        extensions,
        supported_groups,
        ec_point_formats,
        signature_algorithms,
        supported_versions,
        alpn_protocols,
        sni,
    })
}

/// Encodes bytes as lowercase hexadecimal.
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Computes the legacy MD5 digest (used for JA3 fingerprint parity only).
fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let mut k = [0u32; 64];
    for (i, item) in k.iter_mut().enumerate() {
        *item = (((i as f64) + 1.0).sin().abs() * 4_294_967_296.0) as u32;
    }

    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0 = 0x6745_2301u32;
    let mut b0 = 0xefcd_ab89u32;
    let mut c0 = 0x98ba_dcfeu32;
    let mut d0 = 0x1032_5476u32;

    for block in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, word) in m.iter_mut().enumerate() {
            let b = &block[i * 4..i * 4 + 4];
            *word = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }
        let mut a = a0;
        let mut b = b0;
        let mut c = c0;
        let mut d = d0;
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a
                .wrapping_add(f)
                .wrapping_add(k[i])
                .wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

/// Maps a TLS version to its two-digit JA4 label.
fn tls_version_for_ja4(version: u16) -> String {
    match version {
        0x0301 => "10".into(),
        0x0302 => "11".into(),
        0x0303 => "12".into(),
        0x0304 => "13".into(),
        other => format!("{:02}", other & 0xFF),
    }
}

/// Computes JA3/JA4/JA4_r fingerprints from a ClientHello record.
pub fn fingerprints_from_client_hello(record: &[u8]) -> Result<Fingerprints, String> {
    let parsed = parse_client_hello_record(record)?;
    let ja3_full = format!(
        "{},{},{},{},{}",
        parsed.legacy_version,
        parsed
            .ciphers
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join("-"),
        parsed
            .extensions
            .iter()
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("-"),
        parsed
            .supported_groups
            .iter()
            .map(|g| g.to_string())
            .collect::<Vec<_>>()
            .join("-"),
        parsed
            .ec_point_formats
            .iter()
            .map(|f| f.to_string())
            .collect::<Vec<_>>()
            .join("-")
    );
    let ja3 = hex_encode(&md5(ja3_full.as_bytes()));

    let mut sorted_ciphers = parsed.ciphers.clone();
    sorted_ciphers.sort_unstable();
    let cipher_hex = sorted_ciphers
        .iter()
        .map(|c| format!("{c:04x}"))
        .collect::<Vec<_>>()
        .join(",");
    let mut ja4_extensions: Vec<u16> = parsed
        .extensions
        .iter()
        .copied()
        .filter(|e| *e != 0 && *e != 16)
        .collect();
    ja4_extensions.sort_unstable();
    let extension_hex = ja4_extensions
        .iter()
        .map(|e| format!("{e:04x}"))
        .collect::<Vec<_>>()
        .join(",");
    let signature_hex = parsed
        .signature_algorithms
        .iter()
        .map(|a| format!("{a:04x}"))
        .collect::<Vec<_>>()
        .join(",");
    let extension_signature_hex = format!("{extension_hex}_{signature_hex}");

    let max_supported = parsed
        .supported_versions
        .iter()
        .copied()
        .max()
        .unwrap_or(parsed.legacy_version);
    let sni_marker = if !parsed.sni.is_empty() { "d" } else { "i" };
    let alpn = parsed
        .alpn_protocols
        .first()
        .cloned()
        .unwrap_or_else(|| "00".to_string());
    let ja4_a = format!(
        "t{}{}{:02}{:02}{}",
        tls_version_for_ja4(max_supported),
        sni_marker,
        parsed.ciphers.len(),
        parsed.extensions.len(),
        alpn
    );
    let ja4_r = format!("{ja4_a}_{cipher_hex}_{extension_signature_hex}");
    let cipher_hash = hex_encode(digest::digest(&digest::SHA256, cipher_hex.as_bytes()).as_ref());
    let ext_hash = hex_encode(
        digest::digest(&digest::SHA256, extension_signature_hex.as_bytes()).as_ref(),
    );
    let ja4 = format!("{ja4_a}_{}_{}", &cipher_hash[..12], &ext_hash[..12]);

    Ok(Fingerprints {
        ja3_full,
        ja3,
        ja4,
        ja4_r,
    })
}

/// Builds a ClientHello and compares its fingerprints with the Python targets.
pub fn verify_client_hello_ja(
    sni: &str,
    profile: &ClientHelloProfile,
) -> Result<JaMatch, String> {
    let built = build_client_hello(sni, profile)?;
    let fingerprints = fingerprints_from_client_hello(&built.record)?;
    Ok(JaMatch {
        fingerprints,
        expected: [
            ("ja3_full", TARGET_JA3_FULL.to_string()),
            ("ja3", TARGET_JA3.to_string()),
            ("ja4", TARGET_JA4.to_string()),
            ("ja4_r", TARGET_JA4_R.to_string()),
        ],
        padding_len: built.padding_len,
    })
}

/// Asserts that the generated ClientHello matches every target fingerprint.
pub fn assert_client_hello_ja(
    sni: &str,
    profile: &ClientHelloProfile,
) -> Result<JaMatch, String> {
    let result = verify_client_hello_ja(sni, profile)?;
    if !result.ok() {
        return Err(format!(
            "generated ClientHello JA mismatch: actual={:?}",
            result.fingerprints
        ));
    }
    Ok(result)
}

/// Supported TLS 1.3 cipher suite parameters.
#[derive(Clone, Copy)]
struct CipherSpec {
    name: &'static str,
    digest: &'static digest::Algorithm,
    hmac: &'static hmac::Algorithm,
    hash_len: usize,
    key_len: usize,
    aead: &'static aead::Algorithm,
}

/// Maps a wire cipher suite id to its TLS 1.3 parameters.
fn cipher_spec(suite: u16) -> Result<CipherSpec, String> {
    match suite {
        0x1301 => Ok(CipherSpec {
            name: "TLS_AES_128_GCM_SHA256",
            digest: &digest::SHA256,
            hmac: &hmac::HMAC_SHA256,
            hash_len: 32,
            key_len: 16,
            aead: &aead::AES_128_GCM,
        }),
        0x1302 => Ok(CipherSpec {
            name: "TLS_AES_256_GCM_SHA384",
            digest: &digest::SHA384,
            hmac: &hmac::HMAC_SHA384,
            hash_len: 48,
            key_len: 32,
            aead: &aead::AES_256_GCM,
        }),
        0x1303 => Ok(CipherSpec {
            name: "TLS_CHACHA20_POLY1305_SHA256",
            digest: &digest::SHA256,
            hmac: &hmac::HMAC_SHA256,
            hash_len: 32,
            key_len: 32,
            aead: &aead::CHACHA20_POLY1305,
        }),
        other => Err(format!("unsupported TLS 1.3 cipher suite: 0x{other:04x}")),
    }
}

/// Computes a hash of `data` with the suite's transcript digest.
fn hash_bytes(spec: &CipherSpec, data: &[u8]) -> Vec<u8> {
    digest::digest(spec.digest, data).as_ref().to_vec()
}

/// Computes HMAC over `data` with `key`.
fn hmac_bytes(spec: &CipherSpec, key: &[u8], data: &[u8]) -> Vec<u8> {
    let key = hmac::Key::new(*spec.hmac, key);
    hmac::sign(&key, data).as_ref().to_vec()
}

/// HKDF-Extract using the suite hash.
fn hkdf_extract(spec: &CipherSpec, salt: Option<&[u8]>, ikm: &[u8]) -> Vec<u8> {
    let zeros = vec![0u8; spec.hash_len];
    let salt = salt.unwrap_or(&zeros);
    hmac_bytes(spec, salt, ikm)
}

/// HKDF-Expand using the suite hash.
fn hkdf_expand(spec: &CipherSpec, secret: &[u8], info: &[u8], length: usize) -> Vec<u8> {
    let mut output = Vec::with_capacity(length);
    let mut previous: Vec<u8> = Vec::new();
    let mut counter: u8 = 1;
    while output.len() < length {
        let mut input = Vec::with_capacity(previous.len() + info.len() + 1);
        input.extend_from_slice(&previous);
        input.extend_from_slice(info);
        input.push(counter);
        let key = hmac::Key::new(*spec.hmac, secret);
        previous = hmac::sign(&key, &input).as_ref().to_vec();
        output.extend_from_slice(&previous);
        counter = counter.wrapping_add(1);
    }
    output.truncate(length);
    output
}

/// HKDF-Expand-Label as defined by TLS 1.3.
fn hkdf_expand_label(
    spec: &CipherSpec,
    secret: &[u8],
    label: &[u8],
    context: &[u8],
    length: usize,
) -> Result<Vec<u8>, String> {
    let mut full_label = b"tls13 ".to_vec();
    full_label.extend_from_slice(label);
    let mut info = Vec::new();
    push_u16(&mut info, length as u16);
    info.extend_from_slice(&vec_u8(&full_label)?);
    info.extend_from_slice(&vec_u8(context)?);
    Ok(hkdf_expand(spec, secret, &info, length))
}

/// Derives a TLS 1.3 traffic secret from `secret` and a transcript hash.
fn derive_secret(
    spec: &CipherSpec,
    secret: &[u8],
    label: &[u8],
    transcript_hash: &[u8],
) -> Result<Vec<u8>, String> {
    hkdf_expand_label(spec, secret, label, transcript_hash, spec.hash_len)
}

/// AEAD traffic cipher handling sequence-number nonces for one direction.
#[derive(Clone)]
pub struct TrafficCipher {
    key: LessSafeKey,
    iv: [u8; 12],
    sequence: u64,
}

impl TrafficCipher {
    /// Builds a traffic cipher from a TLS 1.3 traffic secret.
    fn new(spec: CipherSpec, secret: &[u8]) -> Result<Self, String> {
        let key_bytes = hkdf_expand_label(&spec, secret, b"key", b"", spec.key_len)?;
        let iv_vec = hkdf_expand_label(&spec, secret, b"iv", b"", 12)?;
        let unbound = UnboundKey::new(spec.aead, &key_bytes)
            .map_err(|_| "failed to derive AEAD key".to_string())?;
        let key = LessSafeKey::new(unbound);
        let mut iv = [0u8; 12];
        iv.copy_from_slice(&iv_vec);
        Ok(Self {
            key,
            iv,
            sequence: 0,
        })
    }

    /// Builds the per-record nonce by XORing the sequence number into the IV.
    fn nonce(&self) -> Nonce {
        let mut n = self.iv;
        let seq = self.sequence.to_be_bytes();
        for (i, b) in seq.iter().enumerate() {
            n[4 + i] ^= *b;
        }
        Nonce::assume_unique_for_key(n)
    }

    /// Decrypts one TLS record and returns `(inner_content_type, plaintext)`.
    pub(crate) fn decrypt_record(
        &mut self,
        header: &[u8],
        ciphertext: &[u8],
    ) -> Result<(u8, Vec<u8>), String> {
        let nonce = self.nonce();
        let mut buf = ciphertext.to_vec();
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(header), &mut buf)
            .map_err(|_| "TLS record decryption failed".to_string())?
            .to_vec();
        self.sequence = self.sequence.wrapping_add(1);
        let mut end = plain.len();
        while end > 0 && plain[end - 1] == 0 {
            end -= 1;
        }
        if end == 0 {
            return Err("TLS inner plaintext has no content type".into());
        }
        let inner_type = plain[end - 1];
        Ok((inner_type, plain[..end - 1].to_vec()))
    }

    /// Encrypts a payload as one TLS 1.3 application data record.
    pub(crate) fn encrypt_record(&mut self, inner_type: u8, content: &[u8]) -> Result<Vec<u8>, String> {
        let nonce = self.nonce();
        let mut plaintext = Vec::with_capacity(content.len() + 1);
        plaintext.extend_from_slice(content);
        plaintext.push(inner_type);
        let ciphertext_len = plaintext.len() + 16;
        let mut header = [0u8; 5];
        header[0] = 0x17;
        header[1] = 0x03;
        header[2] = 0x03;
        header[3] = (ciphertext_len >> 8) as u8;
        header[4] = ciphertext_len as u8;
        self.key
            .seal_in_place_append_tag(nonce, Aad::from(&header[..]), &mut plaintext)
            .map_err(|_| "TLS record encryption failed".to_string())?;
        self.sequence = self.sequence.wrapping_add(1);
        let mut out = Vec::with_capacity(5 + plaintext.len());
        out.extend_from_slice(&header);
        out.extend_from_slice(&plaintext);
        Ok(out)
    }
}

/// Parsed TLS 1.3 ServerHello fields.
struct ServerHello {
    selected_version: u16,
    cipher_suite: u16,
    key_share_group: u16,
    key_share_public: Vec<u8>,
}

/// Parses a plaintext ServerHello handshake message.
fn parse_server_hello(message: &[u8]) -> Result<ServerHello, String> {
    if message.len() < 4 || message[0] != 2 {
        return Err("expected ServerHello".into());
    }
    let body = &message[4..];
    let mut pos = 0usize;
    let legacy_version = take_u16(body, &mut pos)?;
    if legacy_version != 0x0303 {
        return Err(format!(
            "unexpected ServerHello legacy_version: 0x{legacy_version:04x}"
        ));
    }
    if pos + 32 > body.len() {
        return Err("truncated ServerHello random".into());
    }
    let server_random = &body[pos..pos + 32];
    pos += 32;
    let hrr_random: [u8; 32] = [
        0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11, 0xbe, 0x1d, 0x8c, 0x02, 0x1e, 0x65, 0xb8,
        0x91, 0xc2, 0xa2, 0x11, 0x16, 0x7a, 0xbb, 0x8c, 0x5e, 0x07, 0x9e, 0x09, 0xe2, 0xc8, 0xa8,
        0x33, 0x9c,
    ];
    if server_random == hrr_random {
        return Err("TLS 1.3 HelloRetryRequest is not supported".into());
    }
    if pos >= body.len() {
        return Err("truncated ServerHello session id".into());
    }
    let session_id_len = body[pos] as usize;
    pos += 1 + session_id_len;
    let cipher_suite = take_u16(body, &mut pos)?;
    if pos >= body.len() {
        return Err("truncated ServerHello compression method".into());
    }
    let compression_method = body[pos];
    pos += 1;
    if compression_method != 0 {
        return Err("server selected non-null compression".into());
    }
    let extensions_len = take_u16(body, &mut pos)? as usize;
    let end = (pos + extensions_len).min(body.len());
    let mut selected_version = 0u16;
    let mut key_share_group = 0u16;
    let mut key_share_public = Vec::new();
    while pos + 4 <= end {
        let ext_type = take_u16(body, &mut pos)?;
        let ext_len = take_u16(body, &mut pos)? as usize;
        let ext_body = &body[pos..(pos + ext_len).min(body.len())];
        match ext_type {
            43 if ext_body.len() >= 2 => {
                selected_version = u16::from_be_bytes([ext_body[0], ext_body[1]]);
            }
            51 if ext_body.len() >= 4 => {
                key_share_group = u16::from_be_bytes([ext_body[0], ext_body[1]]);
                let key_len = u16::from_be_bytes([ext_body[2], ext_body[3]]) as usize;
                let key_end = (4 + key_len).min(ext_body.len());
                key_share_public = ext_body[4..key_end].to_vec();
            }
            _ => {}
        }
        pos += ext_len;
    }
    if selected_version == 0 {
        return Err("ServerHello did not include supported_versions".into());
    }
    if key_share_public.is_empty() {
        return Err("ServerHello did not include key_share".into());
    }
    Ok(ServerHello {
        selected_version,
        cipher_suite,
        key_share_group,
        key_share_public,
    })
}

/// Extracts the selected ALPN protocol from an EncryptedExtensions message.
fn parse_encrypted_extensions(message: &[u8]) -> Result<String, String> {
    if message.len() < 4 || message[0] != 8 {
        return Err("expected EncryptedExtensions".into());
    }
    let body = &message[4..];
    if body.len() < 2 {
        return Err("truncated EncryptedExtensions".into());
    }
    let extensions_len = u16::from_be_bytes([body[0], body[1]]) as usize;
    let mut pos = 2usize;
    let end = (pos + extensions_len).min(body.len());
    let mut selected_alpn = String::new();
    while pos + 4 <= end {
        let ext_type = u16::from_be_bytes([body[pos], body[pos + 1]]);
        let ext_len = u16::from_be_bytes([body[pos + 2], body[pos + 3]]) as usize;
        let ext_start = pos + 4;
        let ext_body = &body[ext_start..(ext_start + ext_len).min(body.len())];
        if ext_type == 16 && ext_body.len() >= 3 {
            let names_len = u16::from_be_bytes([ext_body[0], ext_body[1]]) as usize;
            if names_len > 0 && 2 < ext_body.len() {
                let name_len = ext_body[2] as usize;
                let name_end = (3 + name_len).min(ext_body.len());
                selected_alpn = String::from_utf8_lossy(&ext_body[3..name_end]).to_string();
            }
        }
        pos = ext_start + ext_len;
    }
    Ok(selected_alpn)
}

/// Accumulates fragmented TLS handshake messages.
struct HandshakeBuffer {
    buffer: Vec<u8>,
}

impl HandshakeBuffer {
    /// Creates an empty handshake message buffer.
    fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    /// Appends decrypted/handshake fragment bytes.
    fn feed(&mut self, data: &[u8]) {
        self.buffer.extend_from_slice(data);
    }

    /// Pops every complete handshake message currently buffered.
    fn pop_messages(&mut self) -> Vec<Vec<u8>> {
        let mut messages = Vec::new();
        loop {
            if self.buffer.len() < 4 {
                break;
            }
            let msg_len = ((self.buffer[1] as usize) << 16)
                | ((self.buffer[2] as usize) << 8)
                | (self.buffer[3] as usize);
            let total = 4 + msg_len;
            if self.buffer.len() < total {
                break;
            }
            messages.push(self.buffer[..total].to_vec());
            self.buffer.drain(..total);
        }
        messages
    }
}

/// Reads one TLS record from a blocking socket; returns `(type, version, header, fragment)`.
fn read_tls_record_sync(
    tcp: &mut TcpStream,
) -> Result<(u8, u16, [u8; 5], Vec<u8>), String> {
    let mut header = [0u8; 5];
    tcp.read_exact(&mut header)
        .map_err(|e| format!("TLS read header failed: {e}"))?;
    let content_type = header[0];
    let version = u16::from_be_bytes([header[1], header[2]]);
    let length = u16::from_be_bytes([header[3], header[4]]) as usize;
    let mut fragment = vec![0u8; length];
    tcp.read_exact(&mut fragment)
        .map_err(|e| format!("TLS read record failed: {e}"))?;
    Ok((content_type, version, header, fragment))
}

/// Returns an error description for a TLS alert record payload.
fn alert_error(fragment: &[u8]) -> String {
    if fragment.len() < 2 {
        return "received malformed TLS alert".into();
    }
    let level = fragment[0];
    let description = fragment[1];
    format!("received TLS alert level={level} description={description}")
}

/// Reads the next plaintext handshake message from the server.
fn pop_first_handshake_message(
    tcp: &mut TcpStream,
    buffer: &mut HandshakeBuffer,
) -> Result<Vec<u8>, String> {
    loop {
        let (content_type, _version, _header, fragment) = read_tls_record_sync(tcp)?;
        match content_type {
            20 => continue,
            21 => return Err(alert_error(&fragment)),
            22 => {
                buffer.feed(&fragment);
                let mut messages = buffer.pop_messages();
                if !messages.is_empty() {
                    if messages.len() > 1 {
                        return Err("unexpected extra plaintext handshake messages".into());
                    }
                    return Ok(messages.remove(0));
                }
            }
            other => {
                return Err(format!(
                    "expected plaintext handshake record, got content type {other}"
                ))
            }
        }
    }
}

/// Established TLS 1.3 session state plus the underlying blocking socket.
pub struct SyncTlsConnection {
    pub tcp: TcpStream,
    pub cipher_suite: String,
    pub selected_alpn: String,
    pub client_cipher: TrafficCipher,
    pub server_cipher: TrafficCipher,
}

/// Generates an X25519 shared secret from the client key and server public key.
fn x25519_shared_secret(
    private_key: EphemeralPrivateKey,
    peer_public: &[u8],
) -> Result<Vec<u8>, String> {
    let peer = UnparsedPublicKey::new(&agreement::X25519, peer_public);
    agreement::agree_ephemeral(private_key, &peer, |secret| secret.to_vec())
        .map_err(|_| "X25519 key agreement failed".to_string())
}

/// Sends the custom ClientHello and completes a TLS 1.3 handshake on `tcp`.
///
/// Mirrors the Python reference: Certificate/CertificateVerify messages are
/// folded into the transcript and Finished is verified, but the server
/// certificate chain itself is not validated.
pub fn handshake_sync(
    mut tcp: TcpStream,
    sni: &str,
    profile: &ClientHelloProfile,
) -> Result<SyncTlsConnection, String> {
    let built = build_client_hello(sni, profile)?;
    tcp.write_all(&built.record)
        .map_err(|e| format!("TLS write ClientHello failed: {e}"))?;

    let mut plaintext_buffer = HandshakeBuffer::new();
    let server_hello_msg = pop_first_handshake_message(&mut tcp, &mut plaintext_buffer)?;
    let mut transcript = built.handshake.clone();
    transcript.extend_from_slice(&server_hello_msg);

    let server_hello = parse_server_hello(&server_hello_msg)?;
    if server_hello.selected_version != 0x0304 {
        return Err(format!(
            "server selected TLS 0x{:04x}; only TLS 1.3 is supported",
            server_hello.selected_version
        ));
    }
    let spec = cipher_spec(server_hello.cipher_suite)?;
    if server_hello.key_share_group != built.profile.key_share_group {
        return Err(format!(
            "server selected key share group {}; expected {}",
            server_hello.key_share_group, built.profile.key_share_group
        ));
    }
    let shared_secret = x25519_shared_secret(built.private_key, &server_hello.key_share_public)?;

    let zero_secret = vec![0u8; spec.hash_len];
    let empty_hash = hash_bytes(&spec, b"");
    let early_secret = hkdf_extract(&spec, None, &zero_secret);
    let derived_early = derive_secret(&spec, &early_secret, b"derived", &empty_hash)?;
    let handshake_secret = hkdf_extract(&spec, Some(&derived_early), &shared_secret);

    let server_hello_hash = hash_bytes(&spec, &transcript);
    let client_hs_secret = derive_secret(&spec, &handshake_secret, b"c hs traffic", &server_hello_hash)?;
    let server_hs_secret = derive_secret(&spec, &handshake_secret, b"s hs traffic", &server_hello_hash)?;
    let mut server_hs_cipher = TrafficCipher::new(spec, &server_hs_secret)?;
    let mut client_hs_cipher = TrafficCipher::new(spec, &client_hs_secret)?;

    let mut encrypted_buffer = HandshakeBuffer::new();
    let mut selected_alpn = String::new();
    let mut server_finished_verified = false;
    while !server_finished_verified {
        let (content_type, _version, header, fragment) = read_tls_record_sync(&mut tcp)?;
        match content_type {
            20 => continue,
            21 => return Err(alert_error(&fragment)),
            23 => {}
            other => {
                return Err(format!(
                    "expected encrypted handshake record, got content type {other}"
                ))
            }
        }
        let (inner_type, plaintext) = server_hs_cipher.decrypt_record(&header, &fragment)?;
        if inner_type != 22 {
            return Err(format!(
                "expected encrypted handshake content, got inner type {inner_type}"
            ));
        }
        encrypted_buffer.feed(&plaintext);
        for message in encrypted_buffer.pop_messages() {
            match message[0] {
                8 => {
                    selected_alpn = parse_encrypted_extensions(&message)?;
                    transcript.extend_from_slice(&message);
                }
                20 => {
                    let finished_key =
                        hkdf_expand_label(&spec, &server_hs_secret, b"finished", b"", spec.hash_len)?;
                    let hash = hash_bytes(&spec, &transcript);
                    let key = hmac::Key::new(*spec.hmac, &finished_key);
                    hmac::verify(&key, &hash, &message[4..])
                        .map_err(|_| "server Finished verify_data did not match".to_string())?;
                    server_finished_verified = true;
                    transcript.extend_from_slice(&message);
                    break;
                }
                _ => transcript.extend_from_slice(&message),
            }
        }
    }

    let app_traffic_hash = hash_bytes(&spec, &transcript);
    let client_finished_key =
        hkdf_expand_label(&spec, &client_hs_secret, b"finished", b"", spec.hash_len)?;
    let client_verify_data = hmac_bytes(&spec, &client_finished_key, &app_traffic_hash);
    let mut client_finished = vec![0x14];
    push_u24(&mut client_finished, client_verify_data.len());
    client_finished.extend_from_slice(&client_verify_data);

    tcp.write_all(&[0x14, 0x03, 0x03, 0x00, 0x01, 0x01])
        .map_err(|e| format!("TLS write change_cipher_spec failed: {e}"))?;
    let finished_record = client_hs_cipher.encrypt_record(22, &client_finished)?;
    tcp.write_all(&finished_record)
        .map_err(|e| format!("TLS write Finished failed: {e}"))?;

    let derived_handshake = derive_secret(&spec, &handshake_secret, b"derived", &empty_hash)?;
    let master_secret = hkdf_extract(&spec, Some(&derived_handshake), &zero_secret);
    let client_app_secret =
        derive_secret(&spec, &master_secret, b"c ap traffic", &app_traffic_hash)?;
    let server_app_secret =
        derive_secret(&spec, &master_secret, b"s ap traffic", &app_traffic_hash)?;
    let client_cipher = TrafficCipher::new(spec, &client_app_secret)?;
    let server_cipher = TrafficCipher::new(spec, &server_app_secret)?;

    Ok(SyncTlsConnection {
        tcp,
        cipher_suite: spec.name.to_string(),
        selected_alpn,
        client_cipher,
        server_cipher,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies the generated ClientHello matches every Python JA3/JA4 target string.
    #[test]
    fn generated_client_hello_matches_target_ja3_and_ja4() {
        let profile = ClientHelloProfile::default();
        let result = assert_client_hello_ja("show.bilibili.com", &profile).unwrap();
        assert_eq!(result.fingerprints.ja3_full, TARGET_JA3_FULL);
        assert_eq!(result.fingerprints.ja3, TARGET_JA3);
        assert_eq!(result.fingerprints.ja4, TARGET_JA4);
        assert_eq!(result.fingerprints.ja4_r, TARGET_JA4_R);
    }

    /// Checks the padded record length, handshake type and record version.
    #[test]
    fn client_hello_has_target_record_length_and_padding() {
        let profile = ClientHelloProfile::default();
        let built = build_client_hello("show.bilibili.com", &profile).unwrap();
        assert_eq!(built.record.len(), 5 + profile.target_record_payload_len);
        assert!(built.padding_len > 0);
        assert_eq!(built.record[0], 0x16);
        assert_eq!(&built.record[1..3], &[0x03, 0x01]);
    }

    /// Validates the inline MD5 implementation against RFC 1321 test vectors.
    #[test]
    fn md5_known_vectors() {
        assert_eq!(hex_encode(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(
            hex_encode(&md5(b"The quick brown fox jumps over the lazy dog")),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
    }
}
