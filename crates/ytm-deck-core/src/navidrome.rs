use rand::distributions::Alphanumeric;
use rand::Rng;
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavidromeScanOutcome {
    NotConfigured,
    Triggered,
    Failed(String),
}

const MD5_S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

/// Compute RFC 1321 MD5 digest as lowercase 32-character hex string.
pub fn md5_hex(input: &[u8]) -> String {
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, word) in m.iter_mut().enumerate() {
            let off = i * 4;
            *word = u32::from_le_bytes([
                chunk[off],
                chunk[off + 1],
                chunk[off + 2],
                chunk[off + 3],
            ]);
        }

        let mut a = a0;
        let mut b = b0;
        let mut c = c0;
        let mut d = d0;

        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(MD5_K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(MD5_S[i]));
            a = temp;
        }

        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut digest = [0u8; 16];
    digest[0..4].copy_from_slice(&a0.to_le_bytes());
    digest[4..8].copy_from_slice(&b0.to_le_bytes());
    digest[8..12].copy_from_slice(&c0.to_le_bytes());
    digest[12..16].copy_from_slice(&d0.to_le_bytes());

    let mut out = String::with_capacity(32);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn random_salt() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(8)
        .map(char::from)
        .collect()
}

pub fn subsonic_token(password: &str, salt: &str) -> String {
    md5_hex(format!("{password}{salt}").as_bytes())
}

pub fn parse_subsonic_status(json: &Value) -> Result<(), String> {
    let Some(resp) = json.get("subsonic-response") else {
        return Err("Missing subsonic-response in Navidrome reply.".to_string());
    };
    let status = resp.get("status").and_then(Value::as_str).unwrap_or("");
    if status.eq_ignore_ascii_case("ok") {
        return Ok(());
    }
    let msg = resp
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("Navidrome returned status '{status}'"));
    Err(msg)
}

pub async fn trigger_quick_scan(
    base_url: &str,
    username: &str,
    password: &str,
) -> NavidromeScanOutcome {
    let base = base_url.trim().trim_end_matches('/');
    let user = username.trim();
    if base.is_empty() || user.is_empty() || password.is_empty() {
        return NavidromeScanOutcome::NotConfigured;
    }

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(e) => return NavidromeScanOutcome::Failed(format!("HTTP client error: {e}")),
    };

    let salt = random_salt();
    let token = subsonic_token(password, &salt);
    let endpoint = format!("{base}/rest/startScan");

    let resp = match client
        .get(&endpoint)
        .query(&[
            ("u", user),
            ("t", token.as_str()),
            ("s", salt.as_str()),
            ("v", "1.16.1"),
            ("c", "ytm-deck"),
            ("f", "json"),
            ("fullScan", "false"),
        ])
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return NavidromeScanOutcome::Failed(format!("Request failed: {e}")),
    };

    let http_status = resp.status();
    if !http_status.is_success() {
        return NavidromeScanOutcome::Failed(format!("HTTP {http_status}"));
    }

    let json: Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => return NavidromeScanOutcome::Failed(format!("Invalid JSON response: {e}")),
    };

    match parse_subsonic_status(&json) {
        Ok(()) => NavidromeScanOutcome::Triggered,
        Err(err) => NavidromeScanOutcome::Failed(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn md5_hex_matches_rfc1321_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(b"message digest"),
            "f96b697d7cb7938d525a2f31aaf161d0"
        );
    }

    #[test]
    fn subsonic_token_is_32_lowercase_hex_chars() {
        let tok = subsonic_token("secret", "abc12345");
        assert_eq!(tok.len(), 32);
        assert!(tok
            .chars()
            .all(|c| matches!(c, '0'..='9' | 'a'..='f')));
        assert_eq!(tok, md5_hex(b"secretabc12345"));
    }

    #[test]
    fn parse_subsonic_status_handles_ok_and_error() {
        let ok = json!({
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "scanStatus": { "scanning": true, "count": 42 }
            }
        });
        assert!(parse_subsonic_status(&ok).is_ok());

        let failed = json!({
            "subsonic-response": {
                "status": "failed",
                "error": { "code": 40, "message": "Wrong username or password" }
            }
        });
        let err = parse_subsonic_status(&failed).unwrap_err();
        assert_eq!(err, "Wrong username or password");
    }
}
