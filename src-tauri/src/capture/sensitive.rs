//! A08 第二层：按内容识别密钥、访问凭据和（可选的）个人证件号。
//! 只认有固定前缀、固定结构或明确标签的格式，宁可漏掉，不误伤普通文本。
//! 识别只看复制下来的文字，与来源程序无关；没有格式的普通密码认不出来，靠排除名单和“下一次复制不记”兜底。
//! 每类规则都可以在设置里单独开关；个人信息类默认关闭（复制证件号、卡号填表很常见）。

use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Clone, Copy, Serialize)]
pub struct Rule {
    pub id: &'static str,
    pub label: &'static str,
    pub example: &'static str,
    /// 默认是否开启。默认开的规则被关掉时记进 `sensitive_off`，默认关的规则被打开时记进 `sensitive_on`。
    pub default_on: bool,
    #[serde(skip)]
    matches: fn(&str) -> bool,
}

impl Rule {
    pub fn enabled(&self, off: &[String], on: &[String]) -> bool {
        let listed = |list: &[String]| list.iter().any(|id| id == self.id);
        if self.default_on {
            !listed(off)
        } else {
            listed(on)
        }
    }
}

// 顺序决定命中时报哪一条：有固定前缀的在前，靠标签和结构猜的在后。
// 已有规则的 ID 不能改，用户的开关按 ID 记在设置里。
pub const RULES: &[Rule] = &[
    Rule {
        id: "private_key",
        label: "私钥",
        example: "-----BEGIN … PRIVATE KEY-----（PEM、OpenSSH、PGP）、AGE-SECRET-KEY-1…",
        default_on: true,
        matches: private_key,
    },
    Rule {
        id: "github_token",
        label: "代码平台令牌",
        example: "GitHub ghp_…、GitLab glpat-…、npm_…、pypi-…、dckr_pat_…",
        default_on: true,
        matches: code_token,
    },
    Rule {
        id: "ai_api_key",
        label: "AI 服务密钥",
        example: "sk-ant-…、sk-proj-…、DeepSeek / Kimi 等 sk-…、hf_…、gsk_…",
        default_on: true,
        matches: ai_api_key,
    },
    Rule {
        id: "cloud_access_key",
        label: "云服务访问密钥",
        example: "AWS AKIA…、阿里云 LTAI…、腾讯云 AKID…、Google AIza… / ya29.…、Azure、DigitalOcean",
        default_on: true,
        matches: cloud_access_key,
    },
    Rule {
        id: "service_token",
        label: "其他服务密钥",
        example: "Slack xoxb-…、Stripe sk_live_…、Shopify shpat_…、SendGrid SG.…、Notion ntn_…",
        default_on: true,
        matches: service_token,
    },
    Rule {
        id: "jwt",
        label: "登录凭证（JWT）",
        example: "eyJ….eyJ….…",
        default_on: true,
        matches: jwt,
    },
    Rule {
        id: "webhook",
        label: "机器人 Webhook 地址",
        example: "飞书、钉钉、企业微信、Slack、Teams、Discord 的机器人地址，Telegram 机器人 token",
        default_on: true,
        matches: webhook,
    },
    Rule {
        id: "connection_string",
        label: "带密码的连接串",
        example: "postgres://用户:密码@主机、mongodb+srv://…、AccountKey=…",
        default_on: true,
        matches: connection_string,
    },
    Rule {
        id: "auth_header",
        label: "请求头和命令里的凭证",
        example: "Authorization: …、Cookie: …、X-API-Key: …、curl -u 用户:密码",
        default_on: true,
        matches: auth_header,
    },
    Rule {
        id: "labeled_secret",
        label: "带标签的密码和密钥",
        example: "password=…、api_key: …、client_secret=…、密码：…",
        default_on: true,
        matches: labeled_secret,
    },
    Rule {
        id: "cn_id_card",
        label: "身份证号",
        example: "18 位居民身份证号（按校验位识别）",
        default_on: false,
        matches: cn_id_card,
    },
    Rule {
        id: "bank_card",
        label: "银行卡号",
        example: "16–19 位银行卡号（按卡号校验识别）",
        default_on: false,
        matches: bank_card,
    },
];

/// 返回命中的第一条开启的规则。
pub fn detect(text: &str, off: &[String], on: &[String]) -> Option<&'static str> {
    RULES
        .iter()
        .filter(|rule| rule.enabled(off, on))
        .find(|rule| (rule.matches)(text))
        .map(|rule| rule.id)
}

fn alnum(c: char) -> bool {
    c.is_ascii_alphanumeric()
}
fn alpha(c: char) -> bool {
    c.is_ascii_alphabetic()
}
fn upper_digit(c: char) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit()
}
fn hex(c: char) -> bool {
    c.is_ascii_digit() || ('a'..='f').contains(&c)
}
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
fn url_safe(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}
fn base64(c: char) -> bool {
    url_safe(c) || matches!(c, '+' | '/' | '=')
}

/// 一种带固定前缀的 Token：前缀后整段属于 `charset`，长度在 [min, max] 之间（max 为 None 时只要求至少 min）。
type Prefix = (&'static str, fn(char) -> bool, usize, Option<usize>);

/// 任意一处前缀后紧跟一段字符：前面不是 Token 字符（避免嵌在长单词里），后面的长度满足要求。
fn token(text: &str, (prefix, charset, min, max): Prefix) -> bool {
    text.match_indices(prefix).any(|(start, _)| {
        if text[..start].chars().next_back().is_some_and(url_safe) {
            return false;
        }
        let run = text[start + prefix.len()..]
            .chars()
            .take_while(|c| charset(*c))
            .take(max.map_or(usize::MAX, |max| max + 1))
            .count();
        run >= min && max.is_none_or(|max| run <= max)
    })
}

fn any_token(text: &str, prefixes: &[Prefix]) -> bool {
    prefixes.iter().any(|prefix| token(text, *prefix))
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

/// 某个捕获组的值不是占位符的匹配是否存在。
fn captured(re: &Regex, text: &str, accept: impl Fn(&str) -> bool) -> bool {
    re.captures_iter(text)
        .any(|caps| caps.get(1).is_some_and(|value| accept(value.as_str())))
}

/// 文档和示例里常见的占位写法：`<your-key>`、`${TOKEN}`、`xxxx`、`****`、`YOUR_API_KEY` 等。
fn placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let first = value.chars().next();
    first.is_none()
        || value.chars().all(|c| Some(c) == first)
        || matches!(first, Some('$' | '%' | '{' | '<'))
        || value.contains("${")
        || value.contains("{{")
        || value.contains("%(")
        || (value.contains('<') && value.contains('>'))
        || [
            "password",
            "passwd",
            "changeme",
            "example",
            "your",
            "xxx",
            "***",
            "...",
            "…",
            "placeholder",
            "redacted",
            "dummy",
            "sample",
            "undefined",
            "null",
        ]
        .iter()
        .any(|word| lower.contains(word))
}

fn private_key(text: &str) -> bool {
    text.match_indices("-----BEGIN ").any(|(start, matched)| {
        let rest = &text[start + matched.len()..];
        let Some(end) = rest
            .get(..rest.len().min(48))
            .and_then(|head| head.find("-----"))
        else {
            return false;
        };
        let label = &rest[..end];
        label.ends_with("PRIVATE KEY") || label.ends_with("PRIVATE KEY BLOCK")
    }) || token(text, ("AGE-SECRET-KEY-1", upper_digit, 58, Some(58)))
}

fn code_token(text: &str) -> bool {
    any_token(
        text,
        &[
            // GitHub
            ("ghp_", alnum, 36, None),
            ("gho_", alnum, 36, None),
            ("ghu_", alnum, 36, None),
            ("ghs_", alnum, 36, None),
            ("ghr_", alnum, 36, None),
            ("github_pat_", word, 70, None),
            // GitLab
            ("glpat-", url_safe, 20, None),
            ("glptt-", url_safe, 20, None),
            ("gldt-", url_safe, 20, None),
            ("glrt-", url_safe, 20, None),
            ("gloas-", url_safe, 20, None),
            ("glsoat-", url_safe, 20, None),
            ("glft-", url_safe, 20, None),
            ("glimt-", url_safe, 20, None),
            ("glcbt-", url_safe, 20, None),
            ("glagent-", url_safe, 20, None),
            // 包仓库和镜像仓库
            ("npm_", alnum, 36, Some(36)),
            ("pypi-AgEIcHlwaS5vcmc", url_safe, 50, None),
            ("rubygems_", hex, 48, Some(48)),
            ("CLOJARS_", alnum, 60, None),
            ("dckr_pat_", url_safe, 20, None),
            // Databricks、Atlassian
            ("dapi", hex, 32, Some(32)),
            ("ATATT3", base64, 100, None),
        ],
    )
}

fn ai_api_key(text: &str) -> bool {
    // 智谱：32 位十六进制 + 点 + 16 位字母数字。
    static ZHIPU: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"(?:^|[^0-9A-Za-z])[0-9a-f]{32}\.[0-9A-Za-z]{16}(?:$|[^0-9A-Za-z])")
    });
    any_token(
        text,
        &[
            ("sk-ant-", url_safe, 40, None),
            ("sk-proj-", url_safe, 40, None),
            ("sk-svcacct-", url_safe, 40, None),
            ("sk-admin-", url_safe, 40, None),
            ("sk-or-v1-", url_safe, 32, None),
            // 旧版 OpenAI，以及 DeepSeek、Kimi、通义、硅基流动等兼容 OpenAI 格式的 sk- 密钥。
            ("sk-", alnum, 32, None),
            ("hf_", alpha, 34, Some(34)),
            ("api_org_", alpha, 34, Some(34)),
            ("gsk_", alnum, 40, None),
            ("xai-", alnum, 40, None),
            ("pplx-", alnum, 40, None),
        ],
    ) || ZHIPU.is_match(text)
}

fn cloud_access_key(text: &str) -> bool {
    // Azure AD 客户端密钥：3 个字符 + 数字 + Q~ + 31–34 个字符。
    static AZURE_AD: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"(?:^|[^A-Za-z0-9_~.-])[A-Za-z0-9_~.]{3}[0-9]Q~[A-Za-z0-9_~.-]{31,34}(?:$|[^A-Za-z0-9_~.-])",
        )
    });
    any_token(
        text,
        &[
            ("AKIA", upper_digit, 16, Some(16)),
            ("ASIA", upper_digit, 16, Some(16)),
            ("ABIA", upper_digit, 16, Some(16)),
            ("ACCA", upper_digit, 16, Some(16)),
            ("ABSK", base64, 100, None),
            ("LTAI", alnum, 12, Some(30)),
            ("AKID", alnum, 32, Some(40)),
            ("AIza", url_safe, 35, Some(35)),
            ("ya29.", url_safe, 30, None),
            ("GOCSPX-", url_safe, 24, None),
            ("dop_v1_", hex, 64, Some(64)),
            ("doo_v1_", hex, 64, Some(64)),
            ("dor_v1_", hex, 64, Some(64)),
            ("HRKU-AA", url_safe, 50, None),
            ("hvs.", url_safe, 90, None),
            ("hvb.", url_safe, 100, None),
        ],
    ) || AZURE_AD.is_match(text)
}

fn service_token(text: &str) -> bool {
    static SENDGRID: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"(?:^|[^A-Za-z0-9_-])SG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}(?:$|[^A-Za-z0-9_-])")
    });
    // Discord 机器人 token：三段，第一段是用户 ID 的 base64（M、N、O 开头）。
    static DISCORD: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"(?:^|[^A-Za-z0-9_.-])[MNO][A-Za-z0-9_-]{23,25}\.[A-Za-z0-9_-]{6}\.[A-Za-z0-9_-]{27,38}(?:$|[^A-Za-z0-9_.-])",
        )
    });
    let slack = |c: char| alnum(c) || c == '-';
    any_token(
        text,
        &[
            ("xoxb-", slack, 20, None),
            ("xoxp-", slack, 20, None),
            ("xoxa-", slack, 20, None),
            ("xoxr-", slack, 20, None),
            ("xoxs-", slack, 20, None),
            ("xoxe-", slack, 20, None),
            ("xoxe.", slack, 20, None),
            ("xapp-", slack, 20, None),
            ("sk_live_", alnum, 20, None),
            ("rk_live_", alnum, 20, None),
            ("sk_test_", alnum, 20, None),
            ("rk_test_", alnum, 20, None),
            ("shpat_", hex, 32, Some(32)),
            ("shpca_", hex, 32, Some(32)),
            ("shppa_", hex, 32, Some(32)),
            ("shpss_", hex, 32, Some(32)),
            ("SK", hex, 32, Some(32)),
            ("lin_api_", alnum, 40, None),
            ("ntn_", alnum, 40, None),
            ("secret_", alnum, 43, Some(43)),
            ("dp.pt.", alnum, 40, None),
            ("PMAK-", url_safe, 59, None),
            ("sntryu_", hex, 64, Some(64)),
            ("sntrys_", base64, 50, None),
            ("glc_", base64, 32, None),
            ("glsa_", word, 32, None),
            ("ops_eyJ", base64, 100, None),
            ("xkeysib-", url_safe, 70, None),
        ],
    ) || SENDGRID.is_match(text)
        || DISCORD.is_match(text)
}

fn jwt(text: &str) -> bool {
    // 三段 base64url，用点分隔：头和载荷都是 JSON（eyJ 开头），每段至少 10 个字符。
    let run = |s: &str| s.bytes().take_while(|b| url_safe(*b as char)).count();
    text.match_indices("eyJ").any(|(start, _)| {
        if text[..start].chars().next_back().is_some_and(url_safe) {
            return false;
        }
        let header = &text[start..];
        let length = run(header);
        let Some(payload) = header[length..].strip_prefix('.') else {
            return false;
        };
        let payload_length = run(payload);
        let Some(signature) = payload[payload_length..].strip_prefix('.') else {
            return false;
        };
        length >= 10 && payload.starts_with("eyJ") && payload_length >= 10 && run(signature) >= 10
    })
}

fn webhook(text: &str) -> bool {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)(?:hooks\.slack\.com/(?:services|workflows|triggers)/[A-Za-z0-9_/-]{20,}",
            r"|\.webhook\.office\.com/webhookb2/[A-Za-z0-9_@./-]{20,}",
            r"|discord(?:app)?\.com/api/webhooks/[0-9]+/[A-Za-z0-9_-]{20,}",
            r"|open\.(?:feishu\.cn|larksuite\.com)/open-apis/bot/v2/hook/[A-Za-z0-9_-]{20,}",
            r"|oapi\.dingtalk\.com/robot/send\?access_token=[A-Za-z0-9_-]{20,}",
            r"|qyapi\.weixin\.qq\.com/cgi-bin/webhook/send\?key=[A-Za-z0-9_-]{20,}",
            r"|api\.telegram\.org/bot[0-9]{6,12}:[A-Za-z0-9_-]{30,})",
        ))
    });
    // Telegram 机器人 token：机器人 ID + 冒号 + AA 开头的 35 个字符。
    static TELEGRAM: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"(?:^|[^A-Za-z0-9_:])[0-9]{8,10}:AA[A-Za-z0-9_-]{33}(?:$|[^A-Za-z0-9_-])")
    });
    URL.is_match(text) || TELEGRAM.is_match(text)
}

fn connection_string(text: &str) -> bool {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)(?-u:\b)(?:postgres(?:ql)?|mysql|mariadb|mongodb(?:\+srv)?|rediss?|amqps?|mssql|sqlserver",
            r"|clickhouse|ftps?|sftp|smtps?|ldaps?|https?|git|ssh)://[^\s:/@'\x22]+:([^\s/@'\x22]+)@[A-Za-z0-9_.-]+",
        ))
    });
    static AZURE: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"(?i)(?-u:\b)(?:AccountKey|SharedAccessKey)=([A-Za-z0-9+/]{20,}={0,2})")
    });
    // ADO.NET / ODBC：同一行里既有主机又有密码。
    static ADO: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"(?i)(?-u:\b)(?:server|data source|host|address)\s*=[^;\r\n]+;[^\r\n]*?(?-u:\b)(?:password|pwd)\s*=\s*([^;'\x22\s]{4,})",
        )
    });
    let real = |value: &str| !placeholder(value);
    captured(&URL, text, real) || captured(&AZURE, text, real) || captured(&ADO, text, real)
}

fn auth_header(text: &str) -> bool {
    static AUTHORIZATION: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"(?i)(?-u:\b)(?:proxy-)?authorization\s*:\s*(?:(?:bearer|basic|token|bot|digest|apikey)\s+)?([A-Za-z0-9_.~+/=-]{16,})",
        )
    });
    static API_KEY_HEADER: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"(?i)(?-u:\b)x-(?:api-key|api-token|auth-token|access-token)\s*:\s*([A-Za-z0-9_.~+/=-]{16,})",
        )
    });
    static COOKIE: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"(?i)(?:^|[\s'\x22])(?:set-)?cookie\s*:\s*[^=\s;]+=([^;\s'\x22]{16,})")
    });
    static CURL_COOKIE: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"(?:^|\s)(?:-b|--cookie)\s+['\x22]?[^=\s'\x22]+=([^;\s'\x22]{16,})")
    });
    static CURL_USER: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"(?i)(?-u:\b)curl(?-u:\b)[^\r\n]*?\s(?:-u|--user)\s*['\x22]?[^\s:'\x22]+:([^\s'\x22]{4,})",
        )
    });
    let real = |value: &str| !placeholder(value);
    [
        &*AUTHORIZATION,
        &*API_KEY_HEADER,
        &*COOKIE,
        &*CURL_COOKIE,
        &*CURL_USER,
    ]
    .iter()
    .any(|re| captured(re, text, real))
}

fn labeled_secret(text: &str) -> bool {
    // 键名以这些词结尾（api_key、DB_PASSWORD、client_secret、access_tokens…），后面跟 = : => :=。
    static ENGLISH: LazyLock<Regex> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)(?:^|[^A-Za-z0-9])[A-Za-z0-9_.-]*?",
            r"(?:password|passwd|passphrase|pwd|secret|token|api[_-]?key|apikey|access[_-]?key",
            r"|private[_-]?key|auth[_-]?key|credentials?)s?['\x22]?\s*(?::=|=>|=|:)\s*['\x22]?",
            r"([^\s'\x22`,;()\[\]{}<>]{8,})",
        ))
    });
    static CHINESE: LazyLock<Regex> =
        LazyLock::new(|| regex(r"(?:密码|口令|密钥|秘钥)\s*[:：=]\s*([!-~]{6,})"));
    captured(&ENGLISH, text, secret_value) || captured(&CHINESE, text, |value| !placeholder(value))
}

/// 英文标签后的值像不像真的密钥：排除占位符、代码里的变量引用和路径，再看字符种类够不够杂。
fn secret_value(value: &str) -> bool {
    static REFERENCE: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^[A-Za-z_$][A-Za-z0-9_$]*(?:\.[A-Za-z_$][A-Za-z0-9_$]*)+$"));
    if placeholder(value)
        || REFERENCE.is_match(value)
        || value.starts_with(['/', '~', '\\', '.'])
        || value.get(1..3) == Some(":\\")
    {
        return false;
    }
    let lower = value.chars().any(|c| c.is_ascii_lowercase());
    let upper = value.chars().any(|c| c.is_ascii_uppercase());
    let digit = value.chars().any(|c| c.is_ascii_digit());
    let symbol = value.chars().any(|c| !c.is_ascii_alphanumeric());
    let kinds = [lower, upper, digit, symbol]
        .into_iter()
        .filter(|b| *b)
        .count();
    kinds >= 3 || (value.len() >= 16 && digit && (lower || upper))
}

fn cn_id_card(text: &str) -> bool {
    static ID: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"(?:^|[^0-9])([1-9][0-9]{5}(?:18|19|20)[0-9]{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12][0-9]|3[01])[0-9]{3}[0-9Xx])(?:$|[^0-9A-Za-z])",
        )
    });
    captured(&ID, text, |id| {
        const WEIGHTS: [u32; 17] = [7, 9, 10, 5, 8, 4, 2, 1, 6, 3, 7, 9, 10, 5, 8, 4, 2];
        let sum: u32 = id
            .bytes()
            .zip(WEIGHTS)
            .map(|(b, w)| u32::from(b - b'0') * w)
            .sum();
        let check = b"10X98765432"[(sum % 11) as usize];
        id.as_bytes()[17].to_ascii_uppercase() == check
    })
}

fn bank_card(text: &str) -> bool {
    // 连续 16–19 位，或者每 4 位用空格、短横分开。
    static CARD: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"(?:^|[^0-9-])([0-9]{16,19}|[0-9]{4}(?:[ -][0-9]{4}){3}(?:[ -]?[0-9]{1,3})?)(?:$|[^0-9-])",
        )
    });
    captured(&CARD, text, |raw| {
        let digits: Vec<u32> = raw.chars().filter_map(|c| c.to_digit(10)).collect();
        if !(16..=19).contains(&digits.len()) || !(3..=6).contains(&digits[0]) {
            return false;
        }
        // 银联卡（62 开头）有一部分不满足 Luhn 校验，按开头认。
        luhn(&digits) || (digits[0] == 6 && digits[1] == 2)
    })
}

fn luhn(digits: &[u32]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| match i % 2 {
            0 => d,
            _ if d * 2 > 9 => d * 2 - 9,
            _ => d * 2,
        })
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(text: &str) -> Option<&'static str> {
        detect(text, &[], &["cn_id_card".into(), "bank_card".into()])
    }

    #[test]
    fn recognizes_high_confidence_secrets() {
        let cases = [
            (
                "-----BEGIN OPENSSH PRIVATE KEY-----\nb3Blbn...\n-----END OPENSSH PRIVATE KEY-----",
                "private_key",
            ),
            ("key:\n-----BEGIN RSA PRIVATE KEY-----\nMIIE", "private_key"),
            ("-----BEGIN PGP PRIVATE KEY BLOCK-----", "private_key"),
            (
                &format!("AGE-SECRET-KEY-1{}", "QZ3".repeat(19) + "Q"),
                "private_key",
            ),
            (
                concat!("token=ghp_", "0123456789abcdefghijABCDEFGHIJ012345"),
                "github_token",
            ),
            (&format!("github_pat_{}", "A1_".repeat(25)), "github_token"),
            ("glpat-abcdefghij0123456789", "github_token"),
            ("glrt-abcdefghij0123456789", "github_token"),
            (&format!("npm_{}", "a1B2".repeat(9)), "github_token"),
            (
                &format!("pypi-AgEIcHlwaS5vcmc{}", "Ab-_".repeat(15)),
                "github_token",
            ),
            (&format!("dckr_pat_{}", "Ab9".repeat(9)), "github_token"),
            (
                &format!("ANTHROPIC_API_KEY=sk-ant-api03-{}", "x".repeat(60)),
                "ai_api_key",
            ),
            (&format!("sk-proj-{}", "Ab9_".repeat(12)), "ai_api_key"),
            // DeepSeek 风格：sk- + 32 位十六进制。测试数据一律拼出来，不写成完整字面量，免得被 GitHub 推送保护当成真密钥。
            (
                &format!("DEEPSEEK_API_KEY=sk-{}", "0123456789abcdef".repeat(2)),
                "ai_api_key",
            ),
            (&format!("hf_{}", "aBcD".repeat(8) + "xy"), "ai_api_key"),
            (&format!("gsk_{}", "Ab9".repeat(18)), "ai_api_key"),
            (
                "0123456789abcdef0123456789abcdef.AbCdEfGh12345678",
                "ai_api_key",
            ),
            (
                concat!("aws_access_key_id = AKIA", "IOSFODNN7EXAMPLE"),
                "cloud_access_key",
            ),
            ("LTAI5tAbCdEfGhIjKlMnOp", "cloud_access_key"),
            (&format!("AKID{}", "a1".repeat(18)), "cloud_access_key"),
            (&format!("AIza{}", "B".repeat(35)), "cloud_access_key"),
            (&format!("ya29.{}", "a0Af_".repeat(10)), "cloud_access_key"),
            (&format!("dop_v1_{}", "ab12".repeat(16)), "cloud_access_key"),
            (
                "AZURE_CLIENT_SECRET=abc8Q~AbCdEfGhIjKlMnOpQrStUvWxYz012345",
                "cloud_access_key",
            ),
            (
                concat!("xoxb-", "123456789012-abcdefghijkl"),
                "service_token",
            ),
            (
                &format!("sk_live_{}", "4eC39HqLyjWDarjtT1zdp7dc"),
                "service_token",
            ),
            (
                &format!("sk_test_{}", "4eC39HqLyjWDarjtT1zdp7dc"),
                "service_token",
            ),
            (&format!("shpat_{}", "0a1b".repeat(8)), "service_token"),
            (
                &format!(
                    "SG.{}.{}",
                    "Ab9_-".repeat(4) + "Ab",
                    "Ab9_-".repeat(8) + "Ab9"
                ),
                "service_token",
            ),
            (&format!("ntn_{}", "1a2B".repeat(12)), "service_token"),
            (
                concat!(
                    "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.",
                    "eyJzdWIiOiIxMjM0NTY3ODkwIn0.",
                    "dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
                ),
                "jwt",
            ),
            (
                concat!(
                    "https://open.feishu.cn/open-apis/bot/v2/hook/",
                    "0a1b2c3d-4e5f-6789-abcd-ef0123456789"
                ),
                "webhook",
            ),
            (
                concat!(
                    "https://oapi.dingtalk.com/robot/send?access_token=",
                    "0a1b2c3d4e5f67890a1b2c3d4e5f6789"
                ),
                "webhook",
            ),
            (
                concat!(
                    "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=",
                    "0a1b2c3d-4e5f-6789-abcd-ef0123456789"
                ),
                "webhook",
            ),
            (
                concat!(
                    "https://hooks.slack.com/services/",
                    "T00000000/B00000000/",
                    "XXXXXXXXXXXXXXXXXXXXXXXX"
                ),
                "webhook",
            ),
            (
                concat!(
                    "BOT_TOKEN 123456789:",
                    "AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw0"
                ),
                "webhook",
            ),
            (
                concat!(
                    "DATABASE_URL=postgres://app:",
                    "S3cr3t-Pa55",
                    "@db.internal:5432/app"
                ),
                "connection_string",
            ),
            (
                concat!(
                    "mongodb+srv://admin:",
                    "hunter2",
                    "@cluster0.abcde.mongodb.net/test"
                ),
                "connection_string",
            ),
            (
                concat!(
                    "DefaultEndpointsProtocol=https;AccountName=demo;AccountKey=",
                    "Zm9vYmFyYmF6cXV4MTIzNDU2Nzg5MA==",
                    ";EndpointSuffix=core.windows.net"
                ),
                "connection_string",
            ),
            (
                concat!(
                    "Server=tcp:db.example.net,1433;Database=app;User ID=sa;Password=",
                    "Pa55w0rd!;"
                ),
                "connection_string",
            ),
            (
                concat!(
                    "curl https://api.example.com -H 'Authorization: Basic ",
                    "dXNlcjpwYXNzd29yZDEyMw=='"
                ),
                "auth_header",
            ),
            (
                "cookie: sessionid=8f14e45fceea167a5a36dedd4bea2543; theme=dark",
                "auth_header",
            ),
            ("X-API-Key: 9f86d081884c7d659a2feaa0c55ad015", "auth_header"),
            ("curl -u admin:Adm1nPass https://example.com", "auth_header"),
            ("DB_PASSWORD=Tr0ub4dor&3", "labeled_secret"),
            ("\"client_secret\": \"Q8a7Zp2LmN4kR9sT\"", "labeled_secret"),
            (
                "api_key: 7d793037a0760186574b0282f2f435e7",
                "labeled_secret",
            ),
            ("账号：zhangsan\n密码：abc123456", "labeled_secret"),
            ("身份证 11010519491231002X", "cn_id_card"),
            ("卡号 4111 1111 1111 1111", "bank_card"),
            ("6222021234567890123", "bank_card"),
        ];
        for (text, rule) in cases {
            assert_eq!(hit(text), Some(rule), "{text}");
        }
    }

    #[test]
    fn ordinary_text_passes() {
        for text in [
            "",
            "你好，世界",
            "-----BEGIN CERTIFICATE-----\nMIID\n-----END CERTIFICATE-----",
            "-----BEGIN PUBLIC KEY-----",
            "ghp_short",
            "AKIA 太短 AKIA123",
            "AKIAIOSFODNN7EXAMPLEXX",
            "MAKIAIOSFODNN7EXAMPLE",
            "the task-proj- plan",
            "sk-ant-short",
            "eyJ only.one",
            "version 1.2.3, see https://example.com/eyJ",
            "xoxb-short",
            // 普通代码、URL、哈希、UUID
            "fn main() { let token = get_token(); let password = form.password; }",
            "const apiKey = process.env.OPENAI_API_KEY;",
            "password: z.string().min(8)",
            "export TOKEN=$GITHUB_TOKEN",
            "max_tokens: 4096",
            "tokenizer = AutoTokenizer.from_pretrained(name)",
            "https://github.com/eiaao/nianlai/pull/65",
            "postgres://localhost:5432/app",
            "commit 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
            "id: 123e4567-e89b-12d3-a456-426614174000",
            "the-risk-assessment-0123456789abcdefghijklmnopqrstuv",
            // 文档里的占位符
            "API_KEY=<your-api-key>",
            "api_key: YOUR_API_KEY",
            "password=********",
            "DATABASE_URL=postgres://user:password@localhost/db",
            "Authorization: Bearer <token>",
            "Authorization: Bearer ${ACCESS_TOKEN}",
            "client_secret: xxxxxxxxxxxxxxxx",
            "密码：请输入密码",
            "密码：******",
            "PWD=/home/user/projects/app2",
            // 不像卡号、证件号的数字
            "订单号 2026121912345678",
            "电话 138 0013 8000",
            "身份证 110105194912310021",
        ] {
            assert_eq!(hit(text), None, "{text}");
        }
    }

    #[test]
    fn rules_follow_their_switches() {
        let text = "AKIAIOSFODNN7EXAMPLE";
        assert_eq!(detect(text, &["cloud_access_key".into()], &[]), None);
        assert_eq!(detect(text, &["jwt".into()], &[]), Some("cloud_access_key"));
        // 默认关的规则要在 sensitive_on 里才生效；放进 sensitive_off 不会反过来打开它。
        let card = "4111111111111111";
        assert_eq!(detect(card, &[], &[]), None);
        assert_eq!(detect(card, &["bank_card".into()], &[]), None);
        assert_eq!(detect(card, &[], &["bank_card".into()]), Some("bank_card"));
    }

    #[test]
    fn rule_ids_are_unique() {
        let mut ids: Vec<_> = RULES.iter().map(|rule| rule.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), RULES.len());
    }

    #[test]
    fn existing_rule_ids_stay() {
        // 用户的开关按 ID 记在设置里，这些 ID 改了就会失效。
        for id in [
            "private_key",
            "github_token",
            "ai_api_key",
            "cloud_access_key",
            "service_token",
            "jwt",
        ] {
            assert!(
                RULES.iter().any(|rule| rule.id == id && rule.default_on),
                "{id}"
            );
        }
        let off: Vec<_> = RULES
            .iter()
            .filter(|rule| !rule.default_on)
            .map(|rule| rule.id)
            .collect();
        assert_eq!(off, ["cn_id_card", "bank_card"]);
    }
}
