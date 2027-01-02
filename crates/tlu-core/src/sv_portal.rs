//! Encryption and HTML/JSON parsers for Thuy Loi University's `sv.tlu.edu.vn`
//! (ASC / PMT-EMS ASP.NET MVC) student portal.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{Datelike, FixedOffset, NaiveDate, TimeZone};
use pbkdf2::pbkdf2_hmac;
use regex::Regex;
use serde_json::{json, Value};
use sha1::Sha1;

use crate::error::{TluError, TluResult};
use crate::models::{
    EducationBlock, EducationProgramProgress, EnrolledCourse, ExamRoom, ProgramInfo,
    ProgramSubjectItem, RegisterPeriod, RegistrationActionResult, RegistrationClass, Semester,
    StudentMark, StudentUser, SubjectRegistrationGroup, TimetableSlot, TuitionDetail, TuitionItem,
    TuitionSummary,
};
use crate::program::{
    is_excluded_gpa_block_name, is_excluded_gpa_subject, summarize_education_program,
};

type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;

/// Fixed IV used by `PMTEncryptData` on `sv.tlu.edu.vn/sinh-vien-dang-nhap.html`.
const PMT_IV: [u8; 16] = [
    0xe8, 0x4a, 0xd6, 0x60, 0xc4, 0x72, 0x1a, 0xe0, 0xe8, 0x4a, 0xd6, 0x60, 0xc4, 0x72, 0x1a, 0xe0,
];
const PMT_SALT: &[u8] = b"CryptographyPMT-EMS";
const PMT_ITERATIONS: u32 = 1000;

/// Encrypt password identically to `PMTEncryptData` on `sv.tlu.edu.vn`:
/// PBKDF2-HMAC-SHA1(private_key_utf8, "CryptographyPMT-EMS", 1000, 16 bytes)
/// followed by AES-128-CBC (PKCS7 padding) with fixed IV, encoded as Base64.
pub fn pmt_encrypt_password(password: &str, private_key: &str) -> String {
    let mut key = [0u8; 16];
    pbkdf2_hmac::<Sha1>(private_key.trim().as_bytes(), PMT_SALT, PMT_ITERATIONS, &mut key);
    let cipher = Aes128CbcEnc::new(&key.into(), &PMT_IV.into());
    let pt = password.as_bytes();
    let mut buf = vec![0u8; pt.len() + 16];
    buf[..pt.len()].copy_from_slice(pt);
    let encrypted = cipher
        .encrypt_padded_mut::<Pkcs7>(&mut buf, pt.len())
        .expect("buffer has space for PKCS7 padding");
    BASE64.encode(encrypted)
}

/// Stable positive 64-bit hash ID for HTML rows that only have string codes/GUIDs.
pub fn stable_id(seed: &str) -> i64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    seed.hash(&mut hasher);
    (hasher.finish() & 0x7FFF_FFFF_FFFF_FFFF) as i64
}

/// Decode common named and numeric HTML entities (`&#225;`, `&#xE1;`, `&amp;`, `&nbsp;`, etc.).
pub fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi_rel) = input[i..].find(';') {
                if semi_rel <= 12 {
                    let entity = &input[i + 1..i + semi_rel];
                    if let Some(decoded) = decode_single_entity(entity) {
                        out.push_str(&decoded);
                        i += semi_rel + 1;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
        let code = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    if let Some(dec) = entity.strip_prefix('#') {
        let code = dec.parse::<u32>().ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    match entity {
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" => Some("'".to_string()),
        "nbsp" => Some(" ".to_string()),
        _ => None,
    }
}

/// Strip HTML tags, decode entities, and collapse whitespace.
pub fn clean_html_text(raw: &str) -> String {
    let mut no_tags = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => {
                in_tag = true;
                no_tags.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => no_tags.push(ch),
            _ => {}
        }
    }
    let decoded = decode_html_entities(&no_tags);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Extract attribute value (double or single quoted) from an HTML tag snippet.
fn extract_attr(tag: &str, name: &str) -> Option<String> {
    let pattern = format!(r#"(?i)\b{}\s*=\s*(?:"([^"]*)"|'([^']*)')"#, regex::escape(name));
    let re = Regex::new(&pattern).ok()?;
    let cap = re.captures(tag)?;
    let raw = cap.get(1).or_else(|| cap.get(2))?.as_str();
    Some(decode_html_entities(raw).trim().to_string())
}

/// Extract `<input name="__RequestVerificationToken" value="...">` from login HTML.
pub fn parse_verification_token(html: &str) -> Option<String> {
    let re = Regex::new(
        r#"(?is)<input[^>]*name=["']__RequestVerificationToken["'][^>]*value=["']([^"']+)["']"#,
    )
    .ok()?;
    if let Some(c) = re.captures(html) {
        return Some(c[1].to_string());
    }
    let re_rev = Regex::new(
        r#"(?is)<input[^>]*value=["']([^"']+)["'][^>]*name=["']__RequestVerificationToken["']"#,
    )
    .ok()?;
    re_rev.captures(html).map(|c| c[1].to_string())
}

/// Extract login error message returned by `POST /sinh-vien-dang-nhap.html` (ASP.NET MVC / AJAX).
pub fn parse_login_error_from_html(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            for key in ["ExceptionMessage", "Message", "message", "error"] {
                if let Some(s) = val.get(key).and_then(Value::as_str) {
                    let s = s.trim();
                    if !s.is_empty() && s != "00" {
                        return Some(s.to_string());
                    }
                }
            }
            if let Some(errs) = val.get("Errors").or_else(|| val.get("errors")) {
                if let Some(obj) = errs.as_object() {
                    let mut msgs = Vec::new();
                    for v in obj.values() {
                        if let Some(arr) = v.get("errors").and_then(Value::as_array) {
                            for e in arr {
                                if let Some(s) = e.as_str() {
                                    msgs.push(s.to_string());
                                }
                            }
                        }
                    }
                    if !msgs.is_empty() {
                        return Some(msgs.join(" • "));
                    }
                }
            }
        }
    }

    // Check ASP.NET validation-summary-errors or flash message
    for pat in [
        r#"(?is)<div[^>]*class="[^"]*validation-summary-errors[^"]*"[^>]*>(.*?)</div>"#,
        r#"(?is)<span[^>]*class="[^"]*field-validation-error[^"]*"[^>]*>(.*?)</span>"#,
        r#"(?is)<div[^>]*id="msg-login-fail"[^>]*>(.*?)</div>"#,
    ] {
        if let Ok(re) = Regex::new(pat) {
            if let Some(cap) = re.captures(body) {
                let txt = clean_html_text(&cap[1]);
                if !txt.is_empty() {
                    return Some(txt);
                }
            }
        }
    }
    None
}

/// Extract administrative class (`Lớp học`, e.g. `66TCNH1`) from any authenticated `sv.tlu.edu.vn` HTML
/// (including `/thong-tin-sinh-vien.html`, `/SinhVienDangKy/HocPhanDaDangKy`, `/SinhVien/GetDanhSachCongNoSinhVien`).
pub fn extract_student_class_from_html(html: &str) -> Option<String> {
    for pat in [
        // Matches `<span lang="dangkyhocphan-lophoc">Lớp học</span>: 66TCNH1` and `Lớp học: <b>66TCNH1</b>`
        r#"(?is)Lớp\s*(?:học|sinh viên)?(?:\s*</?[^>]+>)*\s*:\s*(?:</?[^>]+>\s*)*([A-Za-z0-9._-]{4,24})"#,
        r#"(?is)Lớp\s*(?:học|sinh viên)?[^<]*</[^>]+>\s*<[^>]+>\s*([A-Za-z0-9._-]{4,24})"#,
    ] {
        if let Ok(re) = Regex::new(pat) {
            for cap in re.captures_iter(html) {
                let candidate = clean_html_text(&cap[1]);
                if candidate.chars().any(|c| c.is_ascii_digit())
                    && candidate.chars().any(|c| c.is_ascii_alphabetic())
                {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Extract student name & administrative class (`Lớp học`, e.g. `66TCNH1`) from authenticated `sv.tlu.edu.vn` HTML.
pub fn parse_profile_from_html(html: &str, fallback_code: &str) -> StudentUser {
    let name_re = Regex::new(r#"(?is)class="[^"]*user-account-name[^"]*"[^>]*>(.*?)</a"#).ok();
    let label_name_re =
        Regex::new(r#"(?is)Họ\s*(?:và\s*)?tên(?:\s*</?[^>]+>)*\s*:\s*(?:</?[^>]+>\s*)*([^<\r\n]{2,60})"#).ok();
    let full_name = name_re
        .and_then(|re| re.captures(html))
        .map(|c| clean_html_text(&c[1]))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            label_name_re
                .and_then(|re| re.captures(html))
                .map(|c| clean_html_text(&c[1]))
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| fallback_code.to_string());

    let class_name = extract_student_class_from_html(html).unwrap_or_default();

    let code = fallback_code.trim().to_string();
    StudentUser {
        person_id: stable_id(&code),
        student_code: code,
        full_name,
        class_name,
        email: String::new(),
    }
}

/// Returns `true` if `cls` belongs to the student's default administrative class (e.g. `66TCNH1`),
/// using boundary-safe token matching so `66TCNH1` will NOT falsely match `66TCNH10`.
pub fn is_default_class_for_student(cls: &RegistrationClass, student_class: &str) -> bool {
    let target = student_class.trim().to_uppercase();
    if target.len() < 3 {
        return false;
    }

    let expected = cls
        .raw_json
        .get("expected_class")
        .and_then(Value::as_str)
        .unwrap_or("");

    let haystacks = [expected, cls.code.as_str(), cls.display_code.as_str()];
    for h in haystacks {
        if h.is_empty() {
            continue;
        }
        let upper = h.to_uppercase();
        for tok in upper.split(|c: char| !c.is_ascii_alphanumeric()) {
            if tok == target {
                return true;
            }
        }
    }
    false
}

/// Parse `<select id="{select_id}">` options into `Semester` list (newest first).
pub fn parse_semesters_from_select(html: &str, select_id: &str) -> Vec<Semester> {
    let sel_pat = format!(
        r#"(?is)<select[^>]*id=["']{}["'][^>]*>(.*?)</select>"#,
        regex::escape(select_id)
    );
    let Ok(sel_re) = Regex::new(&sel_pat) else {
        return Vec::new();
    };
    let Some(sel_cap) = sel_re.captures(html) else {
        return Vec::new();
    };
    let inner = &sel_cap[1];
    let opt_re = Regex::new(r#"(?is)<option([^>]*)>(.*?)</option>"#).unwrap();

    let mut out = Vec::new();
    for cap in opt_re.captures_iter(inner) {
        let attrs = &cap[1];
        let label = clean_html_text(&cap[2]);
        let Some(val_str) = extract_attr(attrs, "value") else {
            continue;
        };
        let Ok(id) = val_str.trim().parse::<i64>() else {
            continue;
        };
        if id <= 0 || label.is_empty() {
            continue;
        }
        let is_selected = attrs.to_lowercase().contains("selected");
        let (start_ms, end_ms) = guess_semester_date_range(&label);
        out.push(Semester {
            id,
            semester_code: id.to_string(),
            semester_name: label.clone(),
            start_date: start_ms,
            end_date: end_ms,
            is_current: is_selected,
            ordinal_numbers: id as i32,
            register_periods: vec![RegisterPeriod {
                id,
                name: label,
                start_register_time: 0,
                end_register_time: 0,
                end_unregister_time: 0,
                start_register_time_string: String::new(),
                end_register_time_string: String::new(),
                end_unregister_time_string: String::new(),
            }],
        });
    }

    // Sort newest semester first (highest ID first)
    out.sort_by(|a, b| b.id.cmp(&a.id));
    if !out.iter().any(|s| s.is_current) {
        if let Some(first) = out.first_mut() {
            first.is_current = true;
        }
    }
    out
}

fn guess_semester_date_range(label: &str) -> (i64, i64) {
    let re = Regex::new(r"(20\d{2})\s*[-_]\s*(20\d{2})").unwrap();
    let offset = FixedOffset::east_opt(7 * 3600).unwrap();
    if let Some(cap) = re.captures(label) {
        let y1: i32 = cap[1].parse().unwrap_or(2026);
        let y2: i32 = cap[2].parse().unwrap_or(y1 + 1);
        let is_hk2 = label.starts_with('2')
            || label.to_lowercase().contains("hk 2")
            || label.to_lowercase().contains("học kỳ 2");
        let (start, end) = if is_hk2 {
            (
                NaiveDate::from_ymd_opt(y2, 1, 15).unwrap(),
                NaiveDate::from_ymd_opt(y2, 6, 30).unwrap(),
            )
        } else {
            (
                NaiveDate::from_ymd_opt(y1, 9, 1).unwrap(),
                NaiveDate::from_ymd_opt(y2, 1, 31).unwrap(),
            )
        };
        let s_ms = offset
            .from_local_datetime(&start.and_hms_opt(0, 0, 0).unwrap())
            .single()
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(0);
        let e_ms = offset
            .from_local_datetime(&end.and_hms_opt(23, 59, 59).unwrap())
            .single()
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(0);
        return (s_ms, e_ms);
    }
    (0, 0)
}

fn parse_ddmmyyyy_ms(s: &str) -> i64 {
    let re = Regex::new(r"(\d{1,2})/(\d{1,2})/(\d{4})").unwrap();
    let Some(cap) = re.captures(s) else {
        return 0;
    };
    let d: u32 = cap[1].parse().unwrap_or(1);
    let m: u32 = cap[2].parse().unwrap_or(1);
    let y: i32 = cap[3].parse().unwrap_or(2026);
    let Some(date) = NaiveDate::from_ymd_opt(y, m, d) else {
        return 0;
    };
    let offset = FixedOffset::east_opt(7 * 3600).unwrap();
    offset
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

fn parse_day_of_week_opt(s: &str) -> Option<u8> {
    let lower = s.to_lowercase();
    if let Ok(thu_re) = Regex::new(r"thứ\s*([2-8])") {
        if let Some(cap) = thu_re.captures(&lower) {
            if let Ok(d) = cap[1].parse::<u8>() {
                return Some(d);
            }
        }
    }
    if lower.contains("chủ nhật")
        || lower.contains("chu nhat")
        || Regex::new(r"(?:^|[^a-z0-9])cn(?:[^a-z0-9]|$)")
            .map(|re| re.is_match(&lower))
            .unwrap_or(false)
    {
        return Some(8);
    }
    let re = Regex::new(r"([2-8])").unwrap();
    re.captures(&lower).and_then(|c| c[1].parse::<u8>().ok())
}

fn parse_day_of_week(s: &str) -> u8 {
    parse_day_of_week_opt(s).unwrap_or(2)
}

/// Parse an explicit period range like `"1 - 3"`, `"7–9"`, `"1->3"`, `"1,2,3"` where values are strictly in `1..=15`.
fn parse_explicit_period_range(s: &str) -> Option<(u8, u8)> {
    let range_re = Regex::new(r"(?:^|[^\d/])(\d{1,2})\s*(?:[-–~]|->|→)\s*(\d{1,2})(?:[^\d/]|$)").unwrap();
    for cap in range_re.captures_iter(s) {
        if let (Ok(a), Ok(b)) = (cap[1].parse::<u8>(), cap[2].parse::<u8>()) {
            if (1..=15).contains(&a) && (a..=15).contains(&b) {
                return Some((a, b));
            }
        }
    }
    let comma_re = Regex::new(r"(?:^|[^\d])(\d{1,2}(?:\s*,\s*\d{1,2})+)(?:[^\d]|$)").unwrap();
    if let Some(cap) = comma_re.captures(s) {
        let nums: Vec<u8> = cap[1]
            .split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .filter(|n| (1..=15).contains(n))
            .collect();
        if let (Some(&first), Some(&last)) = (nums.first(), nums.last()) {
            if first <= last {
                return Some((first, last));
            }
        }
    }
    None
}

/// Parse a standalone single period (e.g. `"7"`, `"Tiết 7"`) strictly within `1..=15` (never clamps 30/45/2026 to 15).
fn parse_single_period_strict(s: &str) -> Option<u8> {
    let trimmed = s
        .trim()
        .trim_start_matches("Tiết")
        .trim_start_matches("tiết")
        .trim_start_matches(':')
        .trim();
    let n = trimmed.parse::<u8>().ok()?;
    if (1..=15).contains(&n) {
        Some(n)
    } else {
        None
    }
}

fn parse_period_range(s: &str) -> (u8, u8) {
    if let Some(r) = parse_explicit_period_range(s) {
        return r;
    }
    if let Some(n) = parse_single_period_strict(s) {
        return (n, n);
    }
    (1, 3)
}

/// Extract all `<td>` cells from an HTML `<tr>...</tr>`.
fn extract_td_cells(tr_html: &str) -> Vec<(String, String)> {
    let td_re = Regex::new(r#"(?is)<td([^>]*)>(.*?)</td>"#).unwrap();
    td_re
        .captures_iter(tr_html)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect()
}

/// Parse `POST /SinhVien/GetDanhSachLichTheoTienDo` HTML into `(EnrolledCourse list, ExamRoom list)`.
/// Columns in ASC progress table:
/// STT | Mã HP | Tên môn | TC | Thứ | Tiết(1-2 cols) | Loại lịch | Phòng | Nhóm | Giờ | Hình thức thi | SBD | Bắt đầu | Kết thúc | Giảng viên
pub fn parse_schedule_and_exams_from_progress_html(
    html: &str,
    semester_start_ms: i64,
    student_code: &str,
) -> (Vec<EnrolledCourse>, Vec<ExamRoom>) {
    let Some(tbody_start) = html.find("<tbody") else {
        return (Vec::new(), Vec::new());
    };
    let tbody_slice = &html[tbody_start..];
    let tbody_end = tbody_slice.find("</tbody>").unwrap_or(tbody_slice.len());
    let tbody = &tbody_slice[..tbody_end];

    let tr_re = Regex::new(r"(?is)<tr[^>]*>(.*?)</tr>").unwrap();

    let mut courses_map: HashMap<String, EnrolledCourse> = HashMap::new();
    let mut course_order: Vec<String> = Vec::new();
    let mut exams: Vec<ExamRoom> = Vec::new();

    // Track carried-over course metadata across rowspan rows
    let mut cur_code = String::new();
    let mut cur_name = String::new();
    let mut cur_credits: u8 = 0;

    for tr_cap in tr_re.captures_iter(tbody) {
        let row_html = &tr_cap[1];
        if row_html.contains("Không có dữ liệu") || row_html.contains("notfound") {
            continue;
        }
        let cells = extract_td_cells(row_html);
        if cells.len() < 8 {
            continue;
        }
        let texts: Vec<String> = cells.iter().map(|(_, inner)| clean_html_text(inner)).collect();

        // Full row typically has 15-16 cells (STT, Mã HP, Tên, TC, Thứ, Tiết(1-2), Loại, Phòng, Nhóm, Giờ, Hình thức, SBD, Bắt đầu, Kết thúc, GV)
        // Rowspan continuation row has 11-12 cells (starting at Thứ).
        let (has_prefix, offset) = if texts.len() >= 14 {
            (true, 4usize)
        } else {
            (false, 0usize)
        };

        if has_prefix {
            cur_code = texts[1].clone();
            cur_name = texts[2].clone();
            cur_credits = texts[3].parse::<u8>().unwrap_or(0);
        }
        if cur_name.is_empty() {
            continue;
        }

        let day_str = texts.get(offset).map(String::as_str).unwrap_or("");
        // ASC `GetDanhSachLichTheoTienDo` uses `<th colspan="2">Tiết</th>`:
        // - 2 sub-cells may be `(total_periods="45", range="1 - 3")` OR `(range="1 - 3", total="45")` OR `(start="1", end="3")`
        // - 1 merged cell `<td colspan="2">1 - 3</td>` when `texts.len() < offset + 12`
        let (start_p, end_p, shift) = if texts.len() >= offset + 12 {
            let c1 = texts[offset + 1].as_str();
            let c2 = texts[offset + 2].as_str();
            let (a, b) = if let Some(r) = parse_explicit_period_range(c1) {
                r
            } else if let Some(r) = parse_explicit_period_range(c2) {
                r
            } else {
                match (parse_single_period_strict(c1), parse_single_period_strict(c2)) {
                    (Some(p1), Some(p2)) if p2 >= p1 => (p1, p2),
                    (None, Some(p2)) => (p2, p2),
                    (Some(p1), None) => (p1, p1),
                    (Some(p1), Some(_)) => (p1, p1),
                    (None, None) => (1, 3),
                }
            };
            (a, b, 2usize)
        } else {
            let (a, b) = parse_period_range(texts.get(offset + 1).map(String::as_str).unwrap_or(""));
            (a, b, 1usize)
        };

        let kind_str = texts.get(offset + 1 + shift).cloned().unwrap_or_default();
        let room = texts.get(offset + 2 + shift).cloned().unwrap_or_default();
        let group = texts.get(offset + 3 + shift).cloned().unwrap_or_default();
        let time_str = texts.get(offset + 4 + shift).cloned().unwrap_or_default();
        let exam_method = texts.get(offset + 5 + shift).cloned().unwrap_or_default();
        let sbd = texts.get(offset + 6 + shift).cloned().unwrap_or_default();
        let start_date_str = texts.get(offset + 7 + shift).cloned().unwrap_or_default();
        let end_date_str = texts.get(offset + 8 + shift).cloned().unwrap_or_default();
        let teacher = texts.get(offset + 9 + shift).cloned().unwrap_or_default();

        let start_ms = parse_ddmmyyyy_ms(&start_date_str);
        let end_ms = parse_ddmmyyyy_ms(&end_date_str);

        let kind_lower = kind_str.to_lowercase();
        let is_exam = kind_lower.contains("thi")
            || !sbd.is_empty()
            || !exam_method.is_empty()
            || row_html.contains("color-lichthi");

        if is_exam {
            exams.push(ExamRoom {
                id: stable_id(&format!("exam-{cur_code}-{start_date_str}-{room}-{sbd}")),
                subject_name: cur_name.clone(),
                exam_period_code: String::new(),
                exam_code: sbd,
                student_code: student_code.to_string(),
                exam_date: start_ms,
                start_hour_string: if !time_str.is_empty() {
                    time_str
                } else {
                    format!("Tiết {start_p}–{end_p}")
                },
                room_code: room.clone(),
                room_name: room,
                building_name: String::new(),
                exam_method,
                notes: group,
                expected_students: 0,
                round: 1,
            });
        } else {
            let Some(day) = parse_day_of_week_opt(day_str) else {
                continue;
            };
            let (from_week, to_week) = compute_weeks_from_dates(semester_start_ms, start_ms, end_ms);
            let slot = TimetableSlot {
                id: stable_id(&format!("slot-{cur_code}-{day}-{start_p}-{end_p}-{start_date_str}")),
                day_of_week: day,
                from_week,
                to_week,
                start_date: start_ms,
                end_date: end_ms,
                start_hour: start_p,
                end_hour: end_p,
                start_hour_id: start_p as i64,
                end_hour_id: end_p as i64,
                room_name: room,
                building_name: String::new(),
                teacher_name: teacher.clone(),
            };

            let key = if !cur_code.is_empty() {
                cur_code.clone()
            } else {
                cur_name.clone()
            };
            if !courses_map.contains_key(&key) {
                course_order.push(key.clone());
                courses_map.insert(
                    key.clone(),
                    EnrolledCourse {
                        id: stable_id(&key),
                        subject_name: cur_name.clone(),
                        subject_code: cur_code.clone(),
                        credits: cur_credits,
                        class_code: cur_code.clone(),
                        class_name: group,
                        lecturer_name: teacher,
                        lecturer_email: String::new(),
                        status: kind_str,
                        timetables: Vec::new(),
                    },
                );
            }
            if let Some(c) = courses_map.get_mut(&key) {
                c.timetables.push(slot);
            }
        }
    }

    let courses = course_order
        .into_iter()
        .filter_map(|k| courses_map.remove(&k))
        .collect();
    (courses, exams)
}

fn compute_weeks_from_dates(sem_start_ms: i64, slot_start_ms: i64, slot_end_ms: i64) -> (u8, u8) {
    const WEEK_MS: i64 = 7 * 24 * 3600 * 1000;
    if sem_start_ms > 0 && slot_start_ms >= sem_start_ms {
        let w1 = (((slot_start_ms - sem_start_ms) / WEEK_MS) + 1).clamp(1, 25) as u8;
        let w2 = if slot_end_ms >= slot_start_ms {
            (((slot_end_ms - sem_start_ms) / WEEK_MS) + 1).clamp(w1 as i64, 25) as u8
        } else {
            w1
        };
        (w1, w2)
    } else {
        (1, 16)
    }
}

/// Parse `POST /SinhVien/GetDanhSachLichTheoTuan` weekly HTML grid into `(EnrolledCourse, ExamRoom)`
/// as a complement/fallback when progress schedule is empty.
pub fn parse_schedule_and_exams_from_weekly_html(
    html: &str,
    student_code: &str,
) -> (Vec<EnrolledCourse>, Vec<ExamRoom>) {
    // Parse header dates: <th><span>Thứ 2</span><br>28/12/2026</th>
    let th_re = Regex::new(r"(?is)<th[^>]*>(.*?)</th>").unwrap();
    let mut col_dates: Vec<(u8, i64)> = Vec::new();
    for (idx, cap) in th_re.captures_iter(html).enumerate() {
        if idx == 0 {
            continue; // "Ca học"
        }
        let txt = clean_html_text(&cap[1]);
        let day = (idx as u8 + 1).min(8);
        let date_ms = parse_ddmmyyyy_ms(&txt);
        col_dates.push((day, date_ms));
    }

    let Some(tbody_start) = html.find("<tbody") else {
        return (Vec::new(), Vec::new());
    };
    let tbody_slice = &html[tbody_start..];
    let tbody_end = tbody_slice.find("</tbody>").unwrap_or(tbody_slice.len());
    let tbody = &tbody_slice[..tbody_end];

    let tr_re = Regex::new(r"(?is)<tr[^>]*>(.*?)</tr>").unwrap();
    let box_re = Regex::new(r#"(?is)<div[^>]*class="[^"]*content[^"]*"[^>]*>(.*?)</div>"#).unwrap();
    let tiet_re = Regex::new(r"(?i)Tiết\s*:\s*(\d{1,2})\s*[-–]\s*(\d{1,2})").unwrap();
    let room_re = Regex::new(r"(?i)Phòng\s*:\s*([^<\n]+)").unwrap();
    let gv_re = Regex::new(r"(?i)GV\s*:\s*([^<\n]+)").unwrap();

    let mut courses: Vec<EnrolledCourse> = Vec::new();
    let mut exams: Vec<ExamRoom> = Vec::new();

    for tr_cap in tr_re.captures_iter(tbody) {
        let cells = extract_td_cells(&tr_cap[1]);
        for (col_idx, (_, cell_html)) in cells.iter().enumerate().skip(1) {
            let (day, date_ms) = col_dates
                .get(col_idx - 1)
                .copied()
                .unwrap_or(((col_idx as u8 + 1).min(8), 0));

            for box_cap in box_re.captures_iter(cell_html) {
                let inner = &box_cap[1];
                let text = clean_html_text(inner);
                if text.is_empty() {
                    continue;
                }
                let subject = Regex::new(r"(?is)<b[^>]*>(.*?)</b>")
                    .ok()
                    .and_then(|re| re.captures(inner))
                    .map(|c| clean_html_text(&c[1]))
                    .unwrap_or_else(|| text.chars().take(48).collect());
                let (sp, ep) = tiet_re
                    .captures(&text)
                    .map(|c| (c[1].parse::<u8>().unwrap_or(1), c[2].parse::<u8>().unwrap_or(3)))
                    .unwrap_or((1, 3));
                let room = room_re
                    .captures(inner)
                    .map(|c| clean_html_text(&c[1]))
                    .unwrap_or_default();
                let gv = gv_re
                    .captures(inner)
                    .map(|c| clean_html_text(&c[1]))
                    .unwrap_or_default();

                if cell_html.contains("color-lichthi") || text.to_lowercase().contains("lịch thi") {
                    exams.push(ExamRoom {
                        id: stable_id(&format!("wk-exam-{subject}-{date_ms}-{room}")),
                        subject_name: subject,
                        exam_period_code: String::new(),
                        exam_code: String::new(),
                        student_code: student_code.to_string(),
                        exam_date: date_ms,
                        start_hour_string: format!("Tiết {sp}–{ep}"),
                        room_code: room.clone(),
                        room_name: room,
                        building_name: String::new(),
                        exam_method: String::new(),
                        notes: String::new(),
                        expected_students: 0,
                        round: 1,
                    });
                } else {
                    courses.push(EnrolledCourse {
                        id: stable_id(&format!("wk-cls-{subject}-{day}-{sp}")),
                        subject_name: subject.clone(),
                        subject_code: String::new(),
                        credits: 0,
                        class_code: String::new(),
                        class_name: String::new(),
                        lecturer_name: gv.clone(),
                        lecturer_email: String::new(),
                        status: String::new(),
                        timetables: vec![TimetableSlot {
                            id: stable_id(&format!("wk-slot-{subject}-{day}-{sp}-{date_ms}")),
                            day_of_week: day,
                            from_week: 1,
                            to_week: 20,
                            start_date: date_ms,
                            end_date: date_ms,
                            start_hour: sp,
                            end_hour: ep,
                            start_hour_id: sp as i64,
                            end_hour_id: ep as i64,
                            room_name: room,
                            building_name: String::new(),
                            teacher_name: gv,
                        }],
                    });
                }
            }
        }
    }

    (courses, exams)
}

/// Parse Kendo JSON from `POST /SinhVien/GetDienBienCongNoKhoanThuHocPhi` into `TuitionSummary`.
pub fn parse_tuition_from_kendo_json(json_str: &str) -> TluResult<TuitionSummary> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let data = val
        .get("Data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut items = Vec::new();
    let mut total_payable = 0.0;
    let mut total_paid = 0.0;

    for (g_idx, group) in data.iter().enumerate() {
        let group_items = group
            .get("Items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| vec![group.clone()]);

        if group_items.is_empty() {
            continue;
        }

        let sem_name = group_items
            .first()
            .and_then(|it| it.get("Dot").or_else(|| it.get("TenDot")))
            .and_then(Value::as_str)
            .unwrap_or("Học kỳ")
            .to_string();
        let id_dot = group_items
            .first()
            .and_then(|it| it.get("IDDot"))
            .and_then(Value::as_i64)
            .unwrap_or(g_idx as i64 + 1);

        let mut sem_amount = 0.0;
        let mut sem_paid = 0.0;
        let mut details = Vec::new();

        for row in &group_items {
            let name = row
                .get("NoiDung")
                .or_else(|| row.get("TenMonHoc"))
                .and_then(Value::as_str)
                .unwrap_or("Học phần")
                .trim()
                .to_string();
            let credits = row.get("SoTinChi").and_then(Value::as_i64).unwrap_or(0);
            let muc_nop = row
                .get("MucNop")
                .or_else(|| row.get("MucPhiBanDau"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let da_nop = row.get("SoTienNop").and_then(Value::as_f64).unwrap_or(0.0);
            let tru_no = row.get("TruNo").and_then(Value::as_f64).unwrap_or(0.0);
            let khau_tru = row.get("KhauTru").and_then(Value::as_f64).unwrap_or(0.0);

            sem_amount += muc_nop;
            sem_paid += da_nop + tru_no + khau_tru;

            let note = if credits > 0 {
                format!("{credits} TC")
            } else {
                String::new()
            };
            details.push(TuitionDetail {
                fee_name: name,
                amount: muc_nop,
                total_amount: muc_nop,
                note,
            });
        }

        total_payable += sem_amount;
        total_paid += sem_paid;

        items.push(TuitionItem {
            id: id_dot,
            semester_name: sem_name,
            period_name: String::new(),
            amount: sem_amount,
            amount_paid: sem_paid,
            note: String::new(),
            is_complete: sem_amount <= sem_paid + 0.5,
            is_pending: sem_amount > sem_paid + 0.5,
            details,
        });
    }

    // Show newest semester first
    items.sort_by(|a, b| b.id.cmp(&a.id));

    Ok(TuitionSummary {
        total_payable,
        total_paid,
        remaining_amount: (total_payable - total_paid).max(0.0),
        items,
    })
}

/// Parse `GET /ket-qua-hoc-tap.html` into `Vec<StudentMark>` + optional inferred class code.
pub fn parse_grades_from_html(html: &str) -> (Vec<StudentMark>, String) {
    let Some(tbody_start) = html.find("<tbody") else {
        return (Vec::new(), String::new());
    };
    let tbody_slice = &html[tbody_start..];
    let tbody_end = tbody_slice.find("</tbody>").unwrap_or(tbody_slice.len());
    let tbody = &tbody_slice[..tbody_end];

    let tr_re = Regex::new(r"(?is)<tr[^>]*>(.*?)</tr>").unwrap();
    let mut marks = Vec::new();
    let mut cur_sem = String::new();
    let mut sem_idx: i64 = 0;
    let mut inferred_class = String::new();

    for tr_cap in tr_re.captures_iter(tbody) {
        let row_html = &tr_cap[1];
        if row_html.contains("row-head") {
            let cells = extract_td_cells(row_html);
            if let Some((_, first)) = cells.first() {
                let s = clean_html_text(first);
                if !s.is_empty() {
                    cur_sem = s;
                    sem_idx += 1;
                }
            }
            continue;
        }

        let cells = extract_td_cells(row_html);
        if cells.len() < 4 {
            continue;
        }
        let stt = clean_html_text(&cells[0].1);
        if stt.parse::<u32>().is_err() {
            continue;
        }

        let class_code_full = clean_html_text(&cells[1].1);
        let subject_name = clean_html_text(&cells[2].1);
        let credits = clean_html_text(&cells[3].1).parse::<u8>().unwrap_or(0);

        // Extract subject code & student class from e.g. `241011_ACC101_66TCNH1`
        let parts: Vec<&str> = class_code_full.split('_').collect();
        let subject_code = if parts.len() >= 2 {
            parts[1].to_string()
        } else {
            class_code_full.clone()
        };
        if inferred_class.is_empty() && parts.len() >= 3 {
            let candidate = parts[2].trim();
            if candidate.len() >= 4 && candidate.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                inferred_class = candidate.to_string();
            }
        }

        let mut mark_qt: Option<f64> = None;
        let mut mark_thi: Option<f64> = None;
        let mut mark_tk: Option<f64> = None;
        let mut char_mark = String::new();

        for (attrs, inner) in cells.iter().skip(4) {
            let txt = clean_html_text(inner);
            let title = extract_attr(attrs, "title").unwrap_or_default();
            let parsed_f = txt.replace(',', ".").parse::<f64>().ok();
            match title.as_str() {
                "DiemTBThuongKy" => mark_qt = parsed_f,
                "DiemThi" => mark_thi = parsed_f,
                "DiemTongKet" => mark_tk = parsed_f,
                "DiemChu" => char_mark = txt,
                _ => {}
            }
        }

        let is_calc = !is_excluded_gpa_subject(&subject_code, &subject_name);
        marks.push(StudentMark {
            subject_code,
            subject_name,
            credits,
            mark: mark_tk,
            mark_qt,
            mark_thi,
            char_mark,
            study_time: 1,
            exam_round: 1,
            is_calculate_mark: is_calc,
            semester_id: sem_idx,
            semester_code: cur_sem.clone(),
            semester_name: cur_sem.clone(),
        });
    }

    (marks, inferred_class)
}

/// Extract hidden `#IDCTKStr` value from `/chuong-trinh-khung-theo-khoi-kien-thuc.html`.
pub fn parse_ctk_id_str(html: &str) -> Option<String> {
    let re = Regex::new(r#"(?is)<input[^>]*id=["']IDCTKStr["'][^>]*value=["']([^"']+)["']"#).ok()?;
    re.captures(html).map(|c| c[1].to_string())
}

/// Parse `POST /SinhVien/CTK_ChuongTrinhKhungTheoKhoiKienThucDetail` HTML into `EducationProgramProgress`.
pub fn parse_ctk_blocks_from_html(
    html: &str,
    grades: &[StudentMark],
    class_code: &str,
) -> EducationProgramProgress {
    // Split by each knowledge block header `<span class="section-text">Khối kiến thức: ...</span>`
    let hdr_re = Regex::new(r#"(?is)<span[^>]*class="[^"]*section-text[^"]*"[^>]*>(.*?)</span>"#).unwrap();
    let matches: Vec<(usize, usize, String)> = hdr_re
        .captures_iter(html)
        .map(|c| {
            let m = c.get(0).unwrap();
            let title = clean_html_text(&c[1])
                .trim_start_matches("Khối kiến thức:")
                .trim()
                .to_string();
            (m.start(), m.end(), title)
        })
        .collect();

    let tr_re = Regex::new(r"(?is)<tr[^>]*>(.*?)</tr>").unwrap();
    let min_tc_re = Regex::new(r"(?i)tối thiểu[^0-9]*(\d+)").unwrap();
    let total_tc_re = Regex::new(r"(?i)Tổng STC\s*:\s*(\d+)").unwrap();

    let mut blocks = Vec::new();
    for (idx, (_, end_pos, title)) in matches.iter().enumerate() {
        let next_start = matches
            .get(idx + 1)
            .map(|(s, _, _)| *s)
            .unwrap_or(html.len());
        let section = &html[*end_pos..next_start];

        let excluded = is_excluded_gpa_block_name(title);
        let mut subjects = Vec::new();

        if let Some(tb_s) = section.find("<tbody") {
            let tb_slice = &section[tb_s..];
            let tb_e = tb_slice.find("</tbody>").unwrap_or(tb_slice.len());
            let tbody = &tb_slice[..tb_e];

            for tr_cap in tr_re.captures_iter(tbody) {
                let row_html = &tr_cap[1];
                let cells = extract_td_cells(row_html);
                if cells.len() < 8 {
                    continue;
                }
                let stt = clean_html_text(&cells[0].1);
                if stt.parse::<u32>().is_err() {
                    continue;
                }
                let subj_name = clean_html_text(&cells[2].1);
                let subj_code = clean_html_text(&cells[3].1);
                let credits = clean_html_text(&cells[7].1).parse::<u8>().unwrap_or(0);
                if subj_name.is_empty() {
                    continue;
                }

                let passed_icon = row_html.contains("fa-check-circle")
                    || row_html.contains("class=\"check\"")
                    || row_html.contains("ketqua-icon");

                // Enrich with grades if available
                let matched_mark = grades.iter().find(|m| {
                    (!subj_code.is_empty() && m.subject_code.eq_ignore_ascii_case(&subj_code))
                        || m.subject_name.eq_ignore_ascii_case(&subj_name)
                });
                let char_mark = matched_mark.map(|m| m.char_mark.clone()).unwrap_or_default();
                let has_mark = matched_mark
                    .map(|m| m.mark.is_some() || !m.char_mark.is_empty())
                    .unwrap_or(passed_icon);
                let passed = passed_icon
                    || matched_mark
                        .map(|m| !m.char_mark.is_empty() && !m.char_mark.eq_ignore_ascii_case("F"))
                        .unwrap_or(false);

                let is_counted = !excluded && !is_excluded_gpa_subject(&subj_code, &subj_name);
                subjects.push(ProgramSubjectItem {
                    id: stable_id(&format!("ctk-{idx}-{subj_code}-{subj_name}")),
                    subject_code: subj_code,
                    subject_name: subj_name,
                    credits,
                    has_mark,
                    passed,
                    char_mark,
                    mark_4: None,
                    block_type: 0,
                    is_counted_in_gpa: is_counted,
                });
            }
        }

        if subjects.is_empty() {
            continue;
        }

        let sum_credits: u32 = subjects.iter().map(|s| s.credits as u32).sum();
        let passed_credits: u32 = subjects
            .iter()
            .filter(|s| s.passed)
            .map(|s| s.credits as u32)
            .sum();

        let min_credits = min_tc_re
            .captures(section)
            .and_then(|c| c[1].parse::<u32>().ok())
            .or_else(|| {
                total_tc_re
                    .captures(section)
                    .and_then(|c| c[1].parse::<u32>().ok())
            })
            .unwrap_or(sum_credits);
        let req_credits = min_credits.min(sum_credits).max(if sum_credits > 0 { 1 } else { 0 });

        blocks.push(EducationBlock {
            id: idx as i64 + 1,
            block_type: 0,
            display_name: title.clone(),
            passed_credits: passed_credits.min(req_credits),
            total_credits: req_credits,
            min_credits: req_credits,
            is_complete: passed_credits >= req_credits && req_credits > 0,
            is_excluded_from_gpa: excluded,
            subjects,
            children: Vec::new(),
        });
    }

    let info = ProgramInfo {
        class_code: class_code.to_string(),
        ..ProgramInfo::default()
    };
    summarize_education_program(info, blocks, grades)
}

/// Parse `POST /SinhVienDangKy/MonHocPhanChoDangKy` HTML into `Vec<SubjectRegistrationGroup>`.
pub fn parse_registration_subjects_html(html: &str) -> Vec<SubjectRegistrationGroup> {
    let tr_re = Regex::new(r"(?is)<tr([^>]*)>(.*?)</tr>").unwrap();
    let mut out = Vec::new();

    for cap in tr_re.captures_iter(html) {
        let attrs = &cap[1];
        let body = &cap[2];
        let Some(mamh) = extract_attr(attrs, "data-mamh") else {
            continue;
        };
        if mamh.is_empty() {
            continue;
        }
        let ds_hp = extract_attr(attrs, "data-mahpduochoc").unwrap_or_else(|| mamh.clone());
        let ma_mon_cha = extract_attr(attrs, "data-mhmaster").unwrap_or_default();

        let cells = extract_td_cells(body);
        if cells.len() < 5 {
            continue;
        }
        let subject_name = clean_html_text(&cells[3].1);
        let credits = clean_html_text(&cells[4].1).parse::<u8>().unwrap_or(0);
        if subject_name.is_empty() {
            continue;
        }

        out.push(SubjectRegistrationGroup {
            subject_code: mamh,
            subject_name,
            credits,
            ds_hoc_phan_duoc_hoc: ds_hp,
            ma_mon_cha,
            classes_loaded: false,
            classes: Vec::new(),
        });
    }
    out
}

/// Parse `POST /SinhVienDangKy/HocPhanDaDangKy` HTML into already-registered `Vec<RegistrationClass>`.
pub fn parse_registered_classes_html(html: &str, period_id: i64) -> Vec<RegistrationClass> {
    let Some(tb_s) = html.find("<tbody") else {
        return Vec::new();
    };
    let tb_slice = &html[tb_s..];
    let tb_e = tb_slice.find("</tbody>").unwrap_or(tb_slice.len());
    let tbody = &tb_slice[..tb_e];

    let tr_re = Regex::new(r"(?is)<tr([^>]*)>(.*?)</tr>").unwrap();
    let huy_re = Regex::new(r#"HuyLopHocPhanDangKy\([^,]+,\s*['"]([^'"]+)['"]"#).unwrap();
    let mut out = Vec::new();

    for cap in tr_re.captures_iter(tbody) {
        let row_html = &cap[2];
        if row_html.contains("Không tìm thấy") || row_html.contains("notfound") {
            continue;
        }
        let cells = extract_td_cells(row_html);
        if cells.len() < 6 {
            continue;
        }
        let stt = clean_html_text(&cells[1].1);
        if stt.parse::<u32>().is_err() {
            continue;
        }

        let code = clean_html_text(&cells[2].1);
        let subject_name = clean_html_text(&cells[3].1);
        let expected_class = clean_html_text(&cells[4].1);
        let credits = clean_html_text(&cells[5].1).parse::<u8>().unwrap_or(0);
        let status = cells
            .get(10)
            .map(|(_, c)| clean_html_text(c))
            .unwrap_or_else(|| "Đã đăng ký".to_string());

        let id_dkhp = extract_attr(row_html, "data-idlhpdk").unwrap_or_default();
        let guid_dk = huy_re
            .captures(row_html)
            .map(|c| c[1].to_string())
            .unwrap_or_default();

        let id = stable_id(&format!("reg-{period_id}-{code}"));
        out.push(RegistrationClass {
            id,
            code: code.clone(),
            display_code: if !expected_class.is_empty() {
                format!("{code} ({expected_class})")
            } else {
                code.clone()
            },
            subject_id: stable_id(&subject_name),
            subject_name,
            credits,
            max_student: 0,
            number_student: 0,
            is_selected: true,
            is_full: false,
            is_overlap_server: false,
            status,
            timetables: Vec::new(),
            raw_json: json!({
                "id_dot": period_id,
                "id_loai_dk": 1,
                "guid_lhp": guid_dk,
                "id_dkhp": id_dkhp,
                "guid_dk_lhp": guid_dk,
                "ma_mon_cha": "",
            }),
        });
    }
    out
}

/// Parse `POST /SinhVienDangKy/LopHocPhanChoDangKy` HTML into selectable `Vec<RegistrationClass>`.
/// Supports both 3-column (`STT | Thông tin lớp HP | Đã đăng ký`) and 4+-column ASC tables.
pub fn parse_open_classes_html(
    html: &str,
    period_id: i64,
    subject_code: &str,
    subject_name: &str,
    credits: u8,
    ma_mon_cha: &str,
) -> Vec<RegistrationClass> {
    let tr_re = Regex::new(r"(?is)<tr([^>]*)>(.*?)</tr>").unwrap();
    let cap_re = Regex::new(r"(\d+)\s*/\s*(\d+)").unwrap();
    let code_re = Regex::new(
        r"(?i)Mã\s*(?:lớp\s*học\s*phần|LHP)\s*:\s*([A-Za-z0-9._-]+(?:\s*-\s*[A-Za-z0-9._-]+)?)",
    )
    .unwrap();
    let expected_re = Regex::new(r"(?i)Lớp\s*(?:học\s*)?dự\s*kiến\s*:\s*([A-Za-z0-9._-]+)").unwrap();
    let status_re = Regex::new(r"(?i)Trạng\s*thái\s*:\s*([^|\n]+)").unwrap();
    let mut out = Vec::new();

    for cap in tr_re.captures_iter(html) {
        let attrs = &cap[1];
        let body = &cap[2];
        let guid = extract_attr(attrs, "data-guidlhp")
            .or_else(|| extract_attr(body, "data-guidlhp"))
            .or_else(|| extract_attr(attrs, "data-guid"))
            .unwrap_or_default();
        if guid.is_empty() {
            continue;
        }
        let row_ma_mon_cha = extract_attr(attrs, "data-mhmaster")
            .or_else(|| extract_attr(body, "data-mhmaster"))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ma_mon_cha.to_string());

        let cells = extract_td_cells(body);
        if cells.len() < 2 {
            continue;
        }
        let texts: Vec<String> = cells.iter().map(|(_, c)| clean_html_text(c)).collect();
        let joined = texts.join(" | ");

        // Find capacity cell matching `N/M` (e.g. `45/60`)
        let mut num_sv = 0i32;
        let mut max_sv = 60i32;
        for t in texts.iter().rev() {
            if let Some(c) = cap_re.captures(t) {
                num_sv = c[1].parse().unwrap_or(0);
                max_sv = c[2].parse().unwrap_or(60);
                break;
            }
        }

        // Info cell is usually col 1 (after STT col 0), or col 0 if 2-column
        let info_cell = if texts.len() >= 3 {
            texts[1].clone()
        } else {
            texts[0].clone()
        };

        let code = code_re
            .captures(&joined)
            .map(|c| c[1].trim().to_string())
            .or_else(|| {
                info_cell
                    .split_whitespace()
                    .find(|tok| {
                        (!subject_code.is_empty() && tok.contains(subject_code))
                            || tok.chars().filter(|c| c.is_ascii_digit()).count() >= 5
                    })
                    .map(|s| s.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-').to_string())
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| info_cell.clone());

        let expected_class = expected_re
            .captures(&joined)
            .map(|c| c[1].trim().to_string())
            .or_else(|| {
                if let Some((_, rhs)) = code.split_once('-') {
                    let cand = rhs.trim();
                    if cand.len() >= 4
                        && cand.chars().any(|c| c.is_ascii_digit())
                        && cand.chars().any(|c| c.is_ascii_alphabetic())
                    {
                        return Some(cand.to_string());
                    }
                }
                let parts: Vec<&str> = code.split('_').collect();
                if parts.len() >= 3 {
                    Some(parts[2].to_string())
                } else {
                    None
                }
            })
            .unwrap_or_default();

        let status = status_re
            .captures(&joined)
            .map(|c| c[1].trim().to_string())
            .unwrap_or_else(|| {
                texts
                    .get(3)
                    .cloned()
                    .unwrap_or_default()
            });

        let lower_all = joined.to_lowercase();
        let is_full = (max_sv > 0 && num_sv >= max_sv)
            || lower_all.contains("đã khóa")
            || lower_all.contains("đầy lớp")
            || lower_all.contains("hết chỗ");

        // Compact display label: prefer `code (expected_class)` if info_cell is long
        let display_code = if info_cell.len() > 54 {
            if !expected_class.is_empty() && !code.contains(&expected_class) {
                format!("{code} ({expected_class})")
            } else {
                code.clone()
            }
        } else {
            info_cell.clone()
        };

        let id = stable_id(&format!("lhp-{period_id}-{guid}"));
        out.push(RegistrationClass {
            id,
            code: if code.is_empty() { guid.clone() } else { code },
            display_code: if display_code.is_empty() {
                guid.clone()
            } else {
                display_code
            },
            subject_id: stable_id(subject_code),
            subject_name: subject_name.to_string(),
            credits,
            max_student: max_sv,
            number_student: num_sv,
            is_selected: false,
            is_full,
            is_overlap_server: false,
            status,
            timetables: Vec::new(),
            raw_json: json!({
                "id_dot": period_id,
                "id_loai_dk": 1,
                "guid_lhp": guid,
                "ma_mon_cha": row_ma_mon_cha,
                "expected_class": expected_class,
                "nhom_th": Value::Null,
            }),
        });
    }
    out
}

/// Parse `POST /SinhVienDangKy/ChiTietLopHocPhanChoDangKy` HTML into schedule slots + registration GUID.
/// Handles both multi-column and 2-3 column ASC detail tables where schedule info is packed into 1 cell
/// (including `Tiết 9 -> 10`, `Phòng: 234-A4`, `Dãy nhà: Nhà A4`, `GV: ...`, and multiple `Lịch học:` blocks).
pub fn parse_class_detail_slots_html(
    html: &str,
    semester_start_ms: i64,
) -> (Vec<TimetableSlot>, Option<String>, Option<i32>) {
    let tr_re = Regex::new(r"(?is)<tr([^>]*)>(.*?)</tr>").unwrap();
    let date_re = Regex::new(r"\d{1,2}/\d{1,2}/\d{4}").unwrap();
    let room_re = Regex::new(r"(?i)Phòng\s*:\s*([A-Za-z0-9._-]+)").unwrap();
    let building_re = Regex::new(r"(?i)Dãy\s*nhà\s*:\s*([^|\n]+)").unwrap();
    let gv_re = Regex::new(r"(?i)(?:GV|Giảng\s*viên)\s*:\s*([^|\n]+)").unwrap();
    let tiet_re = Regex::new(r"(?i)Tiết\s*[:\s]*(\d{1,2})\s*(?:[-–~]|->|→)\s*(\d{1,2})").unwrap();
    let split_lich_re = Regex::new(r"(?i)Lịch\s*học\s*:").unwrap();

    let trim_at_next_field = |raw: &str| -> String {
        let mut end = raw.len();
        for marker in [
            "Phòng:",
            "Dãy nhà:",
            "Cơ sở:",
            "GV:",
            "Giảng viên:",
            "Lịch học:",
        ] {
            if let Some(pos) = raw.find(marker) {
                end = end.min(pos);
            }
        }
        if let Some(m) = date_re.find(&raw[..end]) {
            end = end.min(m.start());
        }
        raw[..end].trim().trim_end_matches(',').trim().to_string()
    };

    let mut slots = Vec::new();
    let mut guid_dk: Option<String> = None;
    let mut nhom_th: Option<i32> = None;

    for cap in tr_re.captures_iter(html) {
        let attrs = &cap[1];
        let body = &cap[2];
        if let Some(g) = extract_attr(attrs, "data-guididdk").or_else(|| extract_attr(body, "data-guididdk")) {
            if !g.is_empty() && guid_dk.is_none() {
                guid_dk = Some(g);
            }
        }
        if let Some(n) = extract_attr(attrs, "data-nhomth")
            .or_else(|| extract_attr(body, "data-nhomth"))
            .and_then(|s| s.parse::<i32>().ok())
        {
            if n > 0 && nhom_th.is_none() {
                nhom_th = Some(n);
            }
        }

        let cells = extract_td_cells(body);
        if cells.is_empty() {
            continue;
        }
        let texts: Vec<String> = cells.iter().map(|(_, c)| clean_html_text(c)).collect();
        let joined = texts.join(" | ");
        let lower = joined.to_lowercase();
        if !lower.contains("thứ") && !lower.contains("tiết") && !lower.contains("chủ nhật") {
            continue;
        }

        // Some ASC responses pack multiple `Lịch học:` entries inside one <tr>; split cleanly if so.
        let blocks: Vec<String> = if split_lich_re.find_iter(&joined).count() >= 2 {
            split_lich_re
                .split(&joined)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        } else {
            vec![joined.clone()]
        };

        for block in blocks {
            let block_lower = block.to_lowercase();
            if !block_lower.contains("thứ")
                && !block_lower.contains("tiết")
                && !block_lower.contains("chủ nhật")
            {
                continue;
            }

            let day = parse_day_of_week(&block);
            let (sp, ep) = tiet_re
                .captures(&block)
                .and_then(|c| {
                    let a = c[1].parse::<u8>().ok()?;
                    let b = c[2].parse::<u8>().ok()?;
                    if (1..=15).contains(&a) && (a..=15).contains(&b) {
                        Some((a, b))
                    } else {
                        None
                    }
                })
                .or_else(|| parse_explicit_period_range(&block))
                .unwrap_or((1, 3));

            let dates: Vec<i64> = date_re
                .find_iter(&block)
                .map(|m| parse_ddmmyyyy_ms(m.as_str()))
                .collect();
            let start_ms = dates.first().copied().unwrap_or(0);
            let end_ms = dates.get(1).copied().unwrap_or(start_ms);
            let (w1, w2) = compute_weeks_from_dates(semester_start_ms, start_ms, end_ms);

            let room = room_re
                .captures(&block)
                .map(|c| c[1].trim().to_string())
                .or_else(|| {
                    texts
                        .iter()
                        .find(|t| t.to_lowercase().contains("phòng") || (t.contains('-') && t.len() <= 20))
                        .cloned()
                })
                .unwrap_or_default();
            let building = building_re
                .captures(&block)
                .map(|c| trim_at_next_field(&c[1]))
                .unwrap_or_default();
            let teacher = gv_re
                .captures(&block)
                .map(|c| trim_at_next_field(&c[1]))
                .or_else(|| {
                    texts
                        .iter()
                        .rev()
                        .find(|t| {
                            t.split_whitespace().count() >= 2
                                && !t.contains('/')
                                && !t.to_lowercase().contains("tiết")
                                && !t.to_lowercase().contains("thứ")
                        })
                        .cloned()
                })
                .unwrap_or_default();

            slots.push(TimetableSlot {
                id: stable_id(&format!("dtl-{day}-{sp}-{ep}-{room}-{start_ms}")),
                day_of_week: day,
                from_week: w1,
                to_week: w2,
                start_date: start_ms,
                end_date: end_ms,
                start_hour: sp,
                end_hour: ep,
                start_hour_id: sp as i64,
                end_hour_id: ep as i64,
                room_name: room,
                building_name: building,
                teacher_name: teacher,
            });
        }
    }

    (slots, guid_dk, nhom_th)
}

/// Parse JSON response from `POST /dang-ky-hoc-phan.html` or `POST /SinhVienDangKy/HuyDangKyHocPhan`.
pub fn parse_asc_action_json(body: &str) -> TluResult<RegistrationActionResult> {
    let val: Value = serde_json::from_str(body.trim()).map_err(|_| {
        TluError::RegistrationFailed(format!(
            "Phản hồi đăng ký không hợp lệ: {}",
            clean_html_text(body).chars().take(160).collect::<String>()
        ))
    })?;
    let code = val.get("Code").and_then(Value::as_str).unwrap_or("");
    let msg = val.get("Message").and_then(Value::as_str).unwrap_or("").trim();
    let exc = val
        .get("ExceptionMessage")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();

    if code == "00" {
        Ok(RegistrationActionResult {
            status: 0,
            message: if msg.is_empty() {
                "Đăng ký học phần thành công!".to_string()
            } else {
                msg.to_string()
            },
            success: true,
        })
    } else {
        let err_text = if !exc.is_empty() {
            exc.to_string()
        } else if !msg.is_empty() {
            msg.to_string()
        } else {
            format!("Đăng ký không thành công (mã {code})")
        };
        Err(TluError::RegistrationFailed(err_text))
    }
}

/// Format today's date as epoch ms for `POST /SinhVien/GetDanhSachLichTheoTuan`.
pub fn vn_today_epoch_ms() -> i64 {
    let now = chrono::Utc::now();
    let offset = FixedOffset::east_opt(7 * 3600).unwrap();
    let d = now.with_timezone(&offset).date_naive();
    let _ = d.weekday();
    now.timestamp_millis()
}
