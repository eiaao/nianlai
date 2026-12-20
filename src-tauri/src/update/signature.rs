//! 安装包的发布者签名（minisign 格式，发布时由 `tauri signer sign --app-version` 生成）。
//!
//! 版本文件里的 sha256 和安装包来自同一个发布源，只能防传输损坏；签名用编进程序的公钥校验，
//! 发布源被替换也装不进来。受信注释在签名覆盖范围内，核对其中的文件名和版本号，
//! 防止有人把旧版本的包和签名配上新版本号冒充新版本。

use minisign_verify::{PublicKey, Signature};

/// 发布用的公钥（key id 3DE5BF1DA8C4C8FC）。换密钥时先把新公钥加进来发一版，之后再用新私钥签名。
const PUBLIC_KEYS: &[&str] = &["RWT8yMSoHb/lPTGGOojAfkMySllTMN64su2L80mPysF7YscRCSqJiGzg"];

/// 版本文件里签名文本的长度上限（正常约 350 个字符）。
pub const MAX_CHARS: usize = 1024;

pub fn verify(data: &[u8], signature: &str, file: &str, version: &str) -> Result<(), &'static str> {
    verify_with(PUBLIC_KEYS, data, signature, file, version)
}

fn verify_with(
    keys: &[&str],
    data: &[u8],
    signature: &str,
    file: &str,
    version: &str,
) -> Result<(), &'static str> {
    if signature.trim().is_empty() {
        return Err("missing");
    }
    let signature = Signature::decode(signature).map_err(|_| "malformed")?;
    let trusted = keys
        .iter()
        .filter_map(|key| PublicKey::from_base64(key).ok())
        .any(|key| key.verify(data, &signature, false).is_ok());
    if !trusted {
        return Err("untrusted");
    }
    // 受信注释形如 `timestamp:…\tfile:nianlai-0.1.4-windows-x64-portable.zip\tversion:0.1.4`。
    let comment = signature.trusted_comment();
    let field = |name: &str| {
        comment
            .split('\t')
            .find_map(|part| part.strip_prefix(name)?.strip_prefix(':'))
    };
    if field("file") != Some(file) || field("version") != Some(version) {
        return Err("mismatch");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // 用一次性测试密钥对 b"hello nianlai\n" 签名：
    // tauri signer sign --app-version 9.9.9 nianlai-9.9.9-windows-x64-portable.zip
    const TEST_KEY: &str = "RWTNb8g7fabSbSIiQvE3AyKGxjghk0DRHFgmy+9W09Mhco29+HE5Xe3c";
    const DATA: &[u8] = b"hello nianlai\n";
    const FILE: &str = "nianlai-9.9.9-windows-x64-portable.zip";
    const SIGNATURE: &str = concat!(
        "untrusted comment: signature from tauri secret key\n",
        "RUTNb8g7fabSbeXzg3wo4N0q//B1VHki9zebx2aVpCuatDShCkwdNvz3Gnepxy+y5FpAE2zz1gZWUr5PKKBzjzS6qy2S3AiwvAE=\n",
        "trusted comment: timestamp:1797699384\tfile:nianlai-9.9.9-windows-x64-portable.zip\tversion:9.9.9\n",
        "2BHoXr9eNFlzYjyRzCSW60BIGnGBy9wGwjeffdg6SFCgQqBH4rdjWFgQBAKC2mH4O7tw/M3lVYqk85A1nYfWAg==\n",
    );

    #[test]
    fn accepts_a_package_signed_by_a_known_key() {
        assert_eq!(
            verify_with(&[TEST_KEY], DATA, SIGNATURE, FILE, "9.9.9"),
            Ok(())
        );
        // 换密钥过渡期：名单里任一公钥能验过即可。
        assert_eq!(
            verify_with(&[PUBLIC_KEYS[0], TEST_KEY], DATA, SIGNATURE, FILE, "9.9.9"),
            Ok(())
        );
    }

    #[test]
    fn rejects_missing_malformed_or_foreign_signatures() {
        assert_eq!(
            verify_with(&[TEST_KEY], DATA, "", FILE, "9.9.9"),
            Err("missing")
        );
        assert_eq!(
            verify_with(&[TEST_KEY], DATA, "not a signature", FILE, "9.9.9"),
            Err("malformed")
        );
        // 正式公钥验不过测试密钥签的包。
        assert_eq!(verify(DATA, SIGNATURE, FILE, "9.9.9"), Err("untrusted"));
        assert_eq!(
            verify_with(&[TEST_KEY], b"hello nianlai!\n", SIGNATURE, FILE, "9.9.9"),
            Err("untrusted")
        );
    }

    #[test]
    fn signature_must_be_for_this_file_and_version() {
        // 旧版本的包和签名配上新版本号：签名本身有效，但受信注释里的版本对不上。
        assert_eq!(
            verify_with(&[TEST_KEY], DATA, SIGNATURE, FILE, "10.0.0"),
            Err("mismatch")
        );
        assert_eq!(
            verify_with(
                &[TEST_KEY],
                DATA,
                SIGNATURE,
                "nianlai-9.9.9-macos-universal.dmg",
                "9.9.9"
            ),
            Err("mismatch")
        );
        // 改动受信注释会让全局签名失效。
        let forged = SIGNATURE.replace("version:9.9.9", "version:10.0.0");
        assert_eq!(
            verify_with(&[TEST_KEY], DATA, &forged, FILE, "10.0.0"),
            Err("untrusted")
        );
    }
}
