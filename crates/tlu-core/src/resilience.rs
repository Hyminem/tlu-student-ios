use crate::models::{ExamPeriod, RegisterPeriod};

/// Keywords that indicate a supplementary, summer, English, or special exam/registration period
/// rather than the main regular semester ("Học kỳ chính").
const NON_MAIN_KEYWORDS: &[&str] = &[
    "học kỳ phụ",
    "hoc ky phu",
    "kỳ phụ",
    "ky phu",
    "học kỳ hè",
    "hoc ky he",
    "kỳ hè",
    "ky he",
    "summer",
    "tiếng anh",
    "tieng anh",
    "ôn thi",
    "on thi",
    "kiểm tra",
    "kiem tra",
    "chuẩn đầu ra",
    "chuan dau ra",
    "quốc phòng",
    "quoc phong",
    "an ninh",
    "tốt nghiệp",
    "tot nghiep",
    "học lại",
    "hoc lai",
    "cải thiện",
    "cai thien",
    "đầu vào",
    "dau vao",
];

fn is_main_explicit(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("học kỳ chính")
        || lower.contains("hoc ky chinh")
        || lower.contains("kỳ chính")
        || lower.contains("ky chinh")
        || lower.contains("chính quy")
}

fn is_non_main_period(name: &str) -> bool {
    let lower = name.to_lowercase();
    NON_MAIN_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

/// Pick the default exam period for a semester, strongly preferring **"Học kỳ chính"**
/// instead of supplementary / English / GDQP / graduation periods.
pub fn pick_main_exam_period(periods: &[ExamPeriod]) -> Option<&ExamPeriod> {
    if periods.is_empty() {
        return None;
    }

    // 1. Explicit "Học kỳ chính" / "Kỳ chính" match
    if let Some(p) = periods.iter().find(|p| is_main_explicit(&p.name)) {
        return Some(p);
    }

    // 2. First non-supplementary / non-special period (prefer "Đợt 1" if multiple)
    let normal: Vec<&ExamPeriod> = periods
        .iter()
        .filter(|p| !is_non_main_period(&p.name))
        .collect();
    if !normal.is_empty() {
        if let Some(d1) = normal.iter().find(|p| {
            let l = p.name.to_lowercase();
            l.contains("đợt 1") || l.contains("dot 1")
        }) {
            return Some(*d1);
        }
        return Some(normal[0]);
    }

    // 3. Fallback to first available period
    periods.first()
}

/// Pick the default course registration period for a semester, preferring "Học kỳ chính" / Đợt 1.
pub fn pick_main_register_period(periods: &[RegisterPeriod]) -> Option<&RegisterPeriod> {
    if periods.is_empty() {
        return None;
    }

    if let Some(p) = periods.iter().find(|p| is_main_explicit(&p.name)) {
        return Some(p);
    }

    let normal: Vec<&RegisterPeriod> = periods
        .iter()
        .filter(|p| !is_non_main_period(&p.name))
        .collect();
    if !normal.is_empty() {
        if let Some(d1) = normal.iter().find(|p| {
            let l = p.name.to_lowercase();
            l.contains("đợt 1") || l.contains("dot 1")
        }) {
            return Some(*d1);
        }
        return Some(normal[0]);
    }

    periods.first()
}

/// Known TLU student portal mirror hosts used for automatic failover during congestion.
pub const TLU_MIRROR_HOSTS: &[&str] = &[
    "https://sinhvien1.tlu.edu.vn",
    "https://sinhvien.tlu.edu.vn",
    "https://svbackup.tlu.edu.vn",
];

/// Build an ordered list of candidate hosts starting with the user's preferred host.
pub fn failover_host_list(primary: &str) -> Vec<String> {
    let primary_clean = primary.trim().trim_end_matches('/').to_string();
    let mut hosts = Vec::with_capacity(TLU_MIRROR_HOSTS.len() + 1);
    if !primary_clean.is_empty() {
        hosts.push(primary_clean.clone());
    }
    for &mirror in TLU_MIRROR_HOSTS {
        if !hosts.iter().any(|h| h.eq_ignore_ascii_case(mirror)) {
            hosts.push(mirror.to_string());
        }
    }
    hosts
}

/// Classify whether a TLU error is transient/congestion-related and safe to retry automatically.
pub fn is_retryable_error(err: &crate::error::TluError) -> bool {
    use crate::error::TluError;
    match err {
        TluError::Network(_) => true,
        TluError::Server { status, .. } => matches!(
            *status,
            408 | 429 | 500 | 502 | 503 | 504 | 520..=530
        ),
        TluError::RegistrationFailed(msg) => {
            let l = msg.to_lowercase();
            l.contains("timeout")
                || l.contains("quá tải")
                || l.contains("bận")
                || l.contains("chưa đến thời gian")
                || l.contains("chưa mở")
                || l.contains("try again")
                || l.contains("thử lại")
        }
        _ => false,
    }
}

/// Compute polite backoff duration in milliseconds with deterministic-safe pseudo-jitter
/// (no extra RNG crate required) to avoid thundering-herd retries.
pub fn backoff_delay_ms(base_ms: u64, attempt: u32) -> u64 {
    let capped_exp = attempt.min(3);
    let scaled = base_ms.saturating_mul(1u64 << capped_exp).min(6_000);
    let now_nanos = chrono::Utc::now().timestamp_subsec_nanos() as u64;
    let jitter = now_nanos % 450;
    scaled + jitter
}

/// Result of measuring latency/health of a TLU portal mirror.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostHealth {
    pub host: String,
    pub reachable: bool,
    pub latency_ms: Option<u64>,
    pub detail: String,
}
