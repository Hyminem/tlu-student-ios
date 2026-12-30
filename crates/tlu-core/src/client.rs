use std::collections::HashMap;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE, COOKIE};
use serde_json::Value;

use crate::error::{TluError, TluResult};
use crate::models::{
    AuthToken, CourseHour, EducationBlock, EducationProgramProgress, EnrolledCourse, ExamPeriod,
    ExamRoom, ProgramInfo, ProgramSubjectItem, RegisterPeriod, RegistrationActionResult,
    RegistrationClass, RegistrationPeriodData, SchoolYear, Semester, StudentMark, StudentUser,
    SubjectRegistrationGroup, TimetableSlot, TuitionDetail, TuitionItem, TuitionSummary,
};
use crate::program::{
    build_blocks_from_flat_subjects, is_excluded_gpa_block_name, is_excluded_gpa_subject,
    summarize_education_program,
};
use crate::resilience::{backoff_delay_ms, failover_host_list, is_retryable_error, HostHealth};

/// Default base URL for Thuy Loi University student portal.
pub const DEFAULT_TLU_BASE_URL: &str = "https://sinhvien1.tlu.edu.vn";
const OAUTH_CLIENT_ID: &str = "education_client";
const OAUTH_CLIENT_SECRET: &str = "password";
const MOBILE_UA: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";

fn build_http_client(timeout_secs: u64, connect_secs: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(connect_secs))
        // sinhvien1.tlu.edu.vn serves an incomplete intermediate TLS certificate chain
        // that strict rustls/webpki-roots rejects with UnknownIssuer.
        .danger_accept_invalid_certs(true)
        .http1_only()
        .pool_max_idle_per_host(6)
        .tcp_keepalive(Duration::from_secs(30))
        .gzip(true)
        .deflate(true)
        .brotli(true)
        .user_agent(MOBILE_UA)
        .build()
        .expect("failed to initialize reqwest HTTP client")
}

/// Async HTTP client for calling `sinhvien1.tlu.edu.vn` APIs directly from Rust/iOS,
/// with automatic mirror failover and polite retry for registration rush-hour congestion.
#[derive(Debug, Clone)]
pub struct TluClient {
    base_url: String,
    http: reqwest::Client,
    /// Shorter-timeout client for rapid fail-fast retries during registration congestion.
    fast_http: reqwest::Client,
    token: Option<AuthToken>,
}

impl Default for TluClient {
    fn default() -> Self {
        Self::new(DEFAULT_TLU_BASE_URL)
    }
}

impl TluClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http: build_http_client(25, 12),
            fast_http: build_http_client(10, 6),
            token: None,
        }
    }

    pub fn with_token(base_url: impl Into<String>, token: AuthToken) -> Self {
        let mut client = Self::new(base_url);
        client.token = Some(token);
        client
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn set_base_url(&mut self, base_url: impl Into<String>) {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
    }

    pub fn token(&self) -> Option<&AuthToken> {
        self.token.as_ref()
    }

    pub fn set_token(&mut self, token: AuthToken) {
        self.token = Some(token);
    }

    pub fn clear_token(&mut self) {
        self.token = None;
    }

    /// Authenticate with student code and password via `POST /education/oauth/token`,
    /// automatically failing over to mirror hosts if the primary host is congested (502/503/504/timeout).
    pub async fn login(&mut self, username: &str, password: &str) -> TluResult<AuthToken> {
        let form = [
            ("client_id", OAUTH_CLIENT_ID),
            ("grant_type", "password"),
            ("username", username.trim()),
            ("password", password),
            ("client_secret", OAUTH_CLIENT_SECRET),
        ];

        let hosts = failover_host_list(&self.base_url);
        let mut last_err = TluError::Network("Không có máy chủ khả dụng".to_string());

        for (idx, host) in hosts.iter().enumerate() {
            let url = format!("{host}/education/oauth/token");
            let started = std::time::Instant::now();
            crate::logger::log_info(
                crate::logger::LogCategory::Auth,
                format!("Đăng nhập POST {host}/education/oauth/token"),
                "",
            );
            let attempt_res = self
                .fast_http
                .post(&url)
                .header(ACCEPT, "application/json, text/plain, */*")
                .form(&form)
                .send()
                .await;

            let ms = started.elapsed().as_millis();
            match attempt_res {
                Ok(resp) => {
                    let status = resp.status();
                    let body = match resp.text().await {
                        Ok(t) => t,
                        Err(e) => {
                            let msg = format_reqwest_error(&e);
                            crate::logger::log_error(
                                crate::logger::LogCategory::Auth,
                                format!("Lỗi đọc phản hồi đăng nhập ({ms}ms)"),
                                &msg,
                            );
                            last_err = TluError::Network(msg);
                            continue;
                        }
                    };

                    if status.is_success() {
                        match parse_auth_token(&body) {
                            Ok(token) => {
                                crate::logger::log_info(
                                    crate::logger::LogCategory::Auth,
                                    format!("Đăng nhập thành công ({}, {ms}ms)", status.as_u16()),
                                    format!("host={host}"),
                                );
                                self.base_url = host.clone();
                                self.token = Some(token.clone());
                                return Ok(token);
                            }
                            Err(e) => {
                                crate::logger::log_error(
                                    crate::logger::LogCategory::Auth,
                                    format!("Lỗi parse token đăng nhập ({ms}ms)"),
                                    format!("{e} | body={body}"),
                                );
                                return Err(e);
                            }
                        }
                    }

                    let err = map_login_error(status.as_u16(), &body);
                    crate::logger::log_error(
                        crate::logger::LogCategory::Auth,
                        format!("Đăng nhập thất bại HTTP {} ({ms}ms)", status.as_u16()),
                        format!("{err} | body={body}"),
                    );
                    if !is_retryable_error(&err) {
                        return Err(err);
                    }
                    last_err = err;
                }
                Err(e) => {
                    let msg = format_reqwest_error(&e);
                    crate::logger::log_error(
                        crate::logger::LogCategory::Auth,
                        format!("Lỗi mạng khi đăng nhập ({ms}ms)"),
                        format!("host={host} | {msg}"),
                    );
                    last_err = TluError::Network(msg);
                }
            }

            if idx + 1 < hosts.len() {
                tokio::time::sleep(Duration::from_millis(backoff_delay_ms(250, idx as u32))).await;
            }
        }

        Err(last_err)
    }

    /// Lightweight keep-alive ping to warm up the TLS connection and verify token validity.
    /// Returns round-trip latency in milliseconds.
    pub async fn keep_alive(&self) -> TluResult<u64> {
        let started = std::time::Instant::now();
        let _ = self.get_text_fast("/education/api/users/getCurrentUser").await?;
        Ok(started.elapsed().as_millis() as u64)
    }

    /// Measure response speed and availability across all known TLU portal mirrors.
    pub async fn ping_mirrors(&self) -> Vec<HostHealth> {
        let hosts = failover_host_list(&self.base_url);
        let probe_client = build_http_client(5, 4);
        let mut results = Vec::with_capacity(hosts.len());

        for host in hosts {
            let url = format!("{host}/education/api/semester/semester_info");
            let started = std::time::Instant::now();
            let mut req = probe_client.get(&url).header(ACCEPT, "application/json");
            if let Ok(headers) = self.auth_headers() {
                req = req.headers(headers);
            }

            match req.send().await {
                Ok(resp) => {
                    let ms = started.elapsed().as_millis() as u64;
                    let code = resp.status().as_u16();
                    let ok = code < 500;
                    results.push(HostHealth {
                        host,
                        reachable: ok,
                        latency_ms: Some(ms),
                        detail: if ok {
                            format!("Ổn định ({ms}ms)")
                        } else {
                            format!("Đang nghẽn (HTTP {code})")
                        },
                    });
                }
                Err(_) => {
                    results.push(HostHealth {
                        host,
                        reachable: false,
                        latency_ms: None,
                        detail: "Không phản hồi / Quá tải".to_string(),
                    });
                }
            }
        }

        results
    }

    /// `GET /education/api/users/getCurrentUser`
    pub async fn get_current_user(&self) -> TluResult<StudentUser> {
        let text = self.get_text("/education/api/users/getCurrentUser").await?;
        parse_current_user(&text)
    }

    /// `GET /education/api/semester/semester_info`
    pub async fn get_current_semester(&self) -> TluResult<Semester> {
        let text = self.get_text("/education/api/semester/semester_info").await?;
        parse_semester(&text)
    }

    /// `GET /education/api/schoolyear/1/10000`
    pub async fn get_school_years(&self) -> TluResult<Vec<SchoolYear>> {
        let text = self.get_text("/education/api/schoolyear/1/10000").await?;
        parse_school_years(&text)
    }

    /// `GET /education/api/coursehour/1/1000`
    pub async fn get_course_hours(&self) -> TluResult<Vec<CourseHour>> {
        let text = self.get_text("/education/api/coursehour/1/1000").await?;
        let mut hours = parse_course_hours(&text)?;
        if hours.is_empty() {
            hours = CourseHour::default_tlu_hours();
        }
        Ok(hours)
    }

    /// `GET /education/api/StudentCourseSubject/studentLoginUser/{semester_id}`
    pub async fn get_schedule(&self, semester_id: i64) -> TluResult<Vec<EnrolledCourse>> {
        let path = format!("/education/api/StudentCourseSubject/studentLoginUser/{semester_id}");
        let text = self.get_text(&path).await?;
        parse_enrolled_courses(&text)
    }

    /// `GET /education/api/registerperiod/find/{semester_id}`
    pub async fn get_exam_periods(&self, semester_id: i64) -> TluResult<Vec<ExamPeriod>> {
        let path = format!("/education/api/registerperiod/find/{semester_id}");
        let text = self.get_text(&path).await?;
        parse_exam_periods(&text)
    }

    /// `GET /education/api/semestersubjectexamroom/getListRoomByStudentByLoginUser/{semester_id}/{period_id}/{round}`
    pub async fn get_exam_rooms(
        &self,
        semester_id: i64,
        period_id: i64,
        round: u8,
    ) -> TluResult<Vec<ExamRoom>> {
        let path = format!(
            "/education/api/semestersubjectexamroom/getListRoomByStudentByLoginUser/{semester_id}/{period_id}/{round}"
        );
        let text = self.get_text(&path).await?;
        parse_exam_rooms(&text, round)
    }

    /// `GET /education/api/student/viewstudentpayablebyLoginUser`
    pub async fn get_tuition(&self) -> TluResult<TuitionSummary> {
        let text = self
            .get_text("/education/api/student/viewstudentpayablebyLoginUser")
            .await?;
        parse_tuition(&text)
    }

    /// `GET /education/api/studentsubjectmark/getListStudentMarkBySemesterByLoginUser/0`
    pub async fn get_grades(&self) -> TluResult<Vec<StudentMark>> {
        let text = self
            .get_text("/education/api/studentsubjectmark/getListStudentMarkBySemesterByLoginUser/0")
            .await?;
        parse_student_marks(&text)
    }

    /// Resolve student's `programId` and class/major metadata from `/studentsummarymark/getbystudent`
    /// with fallback to `/student/getstudentbylogin`.
    pub async fn get_program_info(&self) -> TluResult<ProgramInfo> {
        if let Ok(text) = self
            .get_text("/education/api/studentsummarymark/getbystudent")
            .await
        {
            if let Ok(info) = parse_program_info_from_summary(&text) {
                if info.program_id > 0 {
                    return Ok(info);
                }
            }
        }

        let text = self
            .get_text("/education/api/student/getstudentbylogin")
            .await?;
        parse_program_info_from_student(&text)
    }

    /// Fetch curriculum completion tree via
    /// `GET /education/api/studentsubjectmark/checkFinishedEducationProgramOfStudent/tree/studentId/{program_id}`
    /// with fallback to `/education/api/programsubject/tree/{program_id}/1/10000`.
    pub async fn get_education_program(
        &self,
        marks: &[StudentMark],
    ) -> TluResult<EducationProgramProgress> {
        let info = self.get_program_info().await?;
        if info.program_id <= 0 {
            return Err(TluError::Parse(
                "Không tìm thấy mã chương trình đào tạo của sinh viên.".to_string(),
            ));
        }

        let finished_path = format!(
            "/education/api/studentsubjectmark/checkFinishedEducationProgramOfStudent/tree/studentId/{}",
            info.program_id
        );
        if let Ok(text) = self.get_text(&finished_path).await {
            if let Ok(blocks) = parse_education_program_blocks(&text) {
                if !blocks.is_empty() {
                    return Ok(summarize_education_program(info, blocks, marks));
                }
            }
        }

        let fallback_path = format!(
            "/education/api/programsubject/tree/{}/1/10000",
            info.program_id
        );
        let text = self.get_text(&fallback_path).await?;
        let flat = parse_flat_program_subjects(&text)?;
        let blocks = build_blocks_from_flat_subjects(flat);
        Ok(summarize_education_program(info, blocks, marks))
    }

    /// `GET /education/api/cs_reg_mongo/findByPeriod/{person_id}/{period_id}`
    pub async fn get_registration_data(
        &self,
        person_id: i64,
        period_id: i64,
    ) -> TluResult<RegistrationPeriodData> {
        let path = format!("/education/api/cs_reg_mongo/findByPeriod/{person_id}/{period_id}");
        let text = self.get_text(&path).await?;
        parse_registration_data(period_id, &text)
    }

    /// `POST /education/api/cs_reg_mongo/add-register/{person_id}/{period_id}`
    pub async fn register_course(
        &self,
        person_id: i64,
        period_id: i64,
        raw_course_json: &Value,
    ) -> TluResult<RegistrationActionResult> {
        let path = format!("/education/api/cs_reg_mongo/add-register/{person_id}/{period_id}");
        let text = self.send_json(reqwest::Method::POST, &path, raw_course_json).await?;
        let res = parse_registration_action(&text)?;
        if !res.success {
            return Err(TluError::RegistrationFailed(res.message));
        }
        Ok(res)
    }

    /// `DELETE /education/api/cs_reg_mongo/remove-register/{person_id}/{period_id}`
    pub async fn cancel_course(
        &self,
        person_id: i64,
        period_id: i64,
        raw_course_json: &Value,
    ) -> TluResult<RegistrationActionResult> {
        let path = format!("/education/api/cs_reg_mongo/remove-register/{person_id}/{period_id}");
        let text = self
            .send_json(reqwest::Method::DELETE, &path, raw_course_json)
            .await?;
        let res = parse_registration_action(&text)?;
        if !res.success {
            return Err(TluError::RegistrationFailed(res.message));
        }
        Ok(res)
    }

    fn auth_headers(&self) -> TluResult<HeaderMap> {
        let token = self.token.as_ref().ok_or(TluError::Unauthenticated)?;
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));

        let bearer = format!("Bearer {}", token.access_token);
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&bearer).map_err(|e| TluError::Parse(e.to_string()))?,
        );

        if !token.raw_json.is_empty() {
            let encoded = urlencoding::encode(&token.raw_json);
            let cookie = format!("token={encoded}");
            if let Ok(val) = HeaderValue::from_str(&cookie) {
                headers.insert(COOKIE, val);
            }
        }

        Ok(headers)
    }

    /// Switch to the next TLU mirror host cleanly ONLY after an error response.
    pub fn rotate_next_mirror(&mut self) -> String {
        let hosts = failover_host_list(&self.base_url);
        if hosts.len() > 1 {
            self.base_url = hosts[1].clone();
        }
        self.base_url.clone()
    }

    /// Strict single-attempt registration (`POST add-register`) using full timeout (25s)
    /// and NO automatic internal retries, ensuring at most 1 in-flight request so the
    /// school server never receives duplicate/reset packages.
    pub async fn register_course_single_attempt(
        &self,
        person_id: i64,
        period_id: i64,
        raw_course_json: &Value,
    ) -> TluResult<RegistrationActionResult> {
        let path = format!("/education/api/cs_reg_mongo/add-register/{person_id}/{period_id}");
        let course_code = raw_course_json
            .get("code")
            .and_then(Value::as_str)
            .or_else(|| raw_course_json.get("displayName").and_then(Value::as_str))
            .unwrap_or("unknown");
        let text = self
            .send_json_with_client(
                &self.http,
                reqwest::Method::POST,
                &path,
                raw_course_json,
                false,
            )
            .await?;
        match parse_registration_action(&text) {
            Ok(res) if res.success => {
                crate::logger::log_info(
                    crate::logger::LogCategory::Reg,
                    format!("Đăng ký thành công: {course_code}"),
                    format!("msg={} | raw={text}", res.message),
                );
                Ok(res)
            }
            Ok(res) => {
                crate::logger::log_warn(
                    crate::logger::LogCategory::Reg,
                    format!("Server từ chối đăng ký {course_code}: {}", res.message),
                    format!("raw={text}"),
                );
                Err(TluError::RegistrationFailed(res.message))
            }
            Err(e) => {
                crate::logger::log_error(
                    crate::logger::LogCategory::Reg,
                    format!("Lỗi phân tích phản hồi đăng ký {course_code}"),
                    format!("{e} | raw={text}"),
                );
                Err(e)
            }
        }
    }

    async fn get_text(&self, path: &str) -> TluResult<String> {
        self.get_text_with_client(&self.http, path, true).await
    }

    async fn get_text_fast(&self, path: &str) -> TluResult<String> {
        self.get_text_with_client(&self.fast_http, path, true).await
    }

    async fn get_text_with_client(
        &self,
        client: &reqwest::Client,
        path: &str,
        failover: bool,
    ) -> TluResult<String> {
        let headers = self.auth_headers()?;
        let hosts = if failover {
            failover_host_list(&self.base_url)
        } else {
            vec![self.base_url.clone()]
        };

        let mut last_err = TluError::Network("Không có máy chủ khả dụng".to_string());
        for (idx, host) in hosts.iter().enumerate() {
            let url = format!("{host}{path}");
            let started = std::time::Instant::now();
            match client.get(&url).headers(headers.clone()).send().await {
                Ok(resp) => {
                    let status_code = resp.status().as_u16();
                    let ms = started.elapsed().as_millis();
                    match handle_response_text(resp).await {
                        Ok(body) => {
                            crate::logger::log_info(
                                crate::logger::LogCategory::Api,
                                format!("GET {path} → {status_code} ({ms}ms, {}B)", body.len()),
                                "",
                            );
                            return Ok(body);
                        }
                        Err(e) => {
                            crate::logger::log_error(
                                crate::logger::LogCategory::Api,
                                format!("GET {path} → lỗi HTTP {status_code} ({ms}ms)"),
                                e.to_string(),
                            );
                            if !is_retryable_error(&e) {
                                return Err(e);
                            }
                            last_err = e;
                        }
                    }
                }
                Err(e) => {
                    let ms = started.elapsed().as_millis();
                    let msg = format_reqwest_error(&e);
                    crate::logger::log_error(
                        crate::logger::LogCategory::Api,
                        format!("GET {path} → lỗi mạng ({ms}ms)"),
                        format!("host={host} | {msg}"),
                    );
                    last_err = TluError::Network(msg);
                }
            }
            if idx + 1 < hosts.len() {
                tokio::time::sleep(Duration::from_millis(backoff_delay_ms(300, idx as u32))).await;
            }
        }
        Err(last_err)
    }

    async fn send_json(
        &self,
        method: reqwest::Method,
        path: &str,
        payload: &Value,
    ) -> TluResult<String> {
        self.send_json_with_client(&self.http, method, path, payload, true)
            .await
    }

    async fn send_json_with_client(
        &self,
        client: &reqwest::Client,
        method: reqwest::Method,
        path: &str,
        payload: &Value,
        failover: bool,
    ) -> TluResult<String> {
        let mut headers = self.auth_headers()?;
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let body = serde_json::to_string(payload).map_err(|e| TluError::Parse(e.to_string()))?;

        let hosts = if failover {
            failover_host_list(&self.base_url)
        } else {
            vec![self.base_url.clone()]
        };

        let cat = if path.contains("cs_reg_mongo") {
            crate::logger::LogCategory::Reg
        } else {
            crate::logger::LogCategory::Api
        };

        let mut last_err = TluError::Network("Không có máy chủ khả dụng".to_string());
        for (idx, host) in hosts.iter().enumerate() {
            let url = format!("{host}{path}");
            let started = std::time::Instant::now();
            match client
                .request(method.clone(), &url)
                .headers(headers.clone())
                .body(body.clone())
                .send()
                .await
            {
                Ok(resp) => {
                    let status_code = resp.status().as_u16();
                    let ms = started.elapsed().as_millis();
                    match handle_response_text(resp).await {
                        Ok(text) => {
                            crate::logger::log_info(
                                cat,
                                format!("{method} {path} → {status_code} ({ms}ms)"),
                                format!("resp={text}"),
                            );
                            return Ok(text);
                        }
                        Err(e) => {
                            crate::logger::log_error(
                                cat,
                                format!("{method} {path} → lỗi HTTP {status_code} ({ms}ms)"),
                                e.to_string(),
                            );
                            if !is_retryable_error(&e) {
                                return Err(e);
                            }
                            last_err = e;
                        }
                    }
                }
                Err(e) => {
                    let ms = started.elapsed().as_millis();
                    let msg = format_reqwest_error(&e);
                    crate::logger::log_error(
                        cat,
                        format!("{method} {path} → lỗi mạng ({ms}ms)"),
                        format!("host={host} | {msg}"),
                    );
                    last_err = TluError::Network(msg);
                }
            }
            if idx + 1 < hosts.len() {
                tokio::time::sleep(Duration::from_millis(backoff_delay_ms(300, idx as u32))).await;
            }
        }
        Err(last_err)
    }
}

fn format_reqwest_error(err: &reqwest::Error) -> String {
    use std::error::Error;
    let mut parts = vec![err.to_string()];
    let mut src = err.source();
    while let Some(s) = src {
        parts.push(s.to_string());
        src = s.source();
    }
    parts.join(" → ")
}

async fn handle_response_text(resp: reqwest::Response) -> TluResult<String> {
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| TluError::Network(format_reqwest_error(&e)))?;

    if status.as_u16() == 401 || is_invalid_token_body(&body) {
        return Err(TluError::SessionExpired);
    }

    if !status.is_success() {
        let msg = summarize_error_body(status.as_u16(), &body);
        return Err(TluError::Server {
            status: status.as_u16(),
            message: msg,
        });
    }

    Ok(body)
}

fn is_invalid_token_body(body: &str) -> bool {
    let trimmed = body.trim_start();
    trimmed.starts_with('{') && trimmed.contains("\"error\"") && trimmed.contains("invalid_token")
}

pub fn summarize_error_body(status: u16, body: &str) -> String {
    if let Some(msg) = extract_server_message(body) {
        return msg;
    }
    let trimmed = body.trim();
    let lower = trimmed.to_lowercase();
    let is_html = lower.starts_with("<!doctype")
        || lower.starts_with("<html")
        || (lower.contains("<html") && lower.contains("<body"));
    if is_html {
        return match status {
            404 => "Cổng này không hỗ trợ API đăng nhập (/education). Vui lòng dùng sinhvien1.tlu.edu.vn."
                .to_string(),
            502 | 503 | 504 => {
                "Máy chủ TLU đang quá tải hoặc bảo trì, vui lòng thử lại sau.".to_string()
            }
            _ => format!("Máy chủ trả về trang HTML lỗi (HTTP {status})."),
        };
    }
    if trimmed.chars().count() > 220 {
        let truncated: String = trimmed.chars().take(220).collect();
        format!("{truncated}…")
    } else if trimmed.is_empty() {
        format!("Máy chủ phản hồi rỗng (HTTP {status}).")
    } else {
        trimmed.to_string()
    }
}

fn map_login_error(status: u16, body: &str) -> TluError {
    let detail = summarize_error_body(status, body);
    let lower = detail.to_lowercase();
    if status == 400
        || status == 401
        || lower.contains("bad credentials")
        || lower.contains("invalid_grant")
        || lower.contains("unauthorized")
    {
        TluError::InvalidCredentials
    } else {
        TluError::Server {
            status,
            message: detail,
        }
    }
}

fn extract_server_message(body: &str) -> Option<String> {
    let val: Value = serde_json::from_str(body).ok()?;
    for key in ["error_description", "message", "Message", "error"] {
        if let Some(s) = val.get(key).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return Some(s.trim().to_string());
            }
        }
    }
    None
}

// ============================================================================
// Resilient JSON parsers (support camelCase & PascalCase variants from TLU)
// ============================================================================

fn get_ci<'a>(obj: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    for &k in keys {
        if let Some(v) = obj.get(k) {
            if !v.is_null() {
                return Some(v);
            }
        }
    }
    None
}

fn as_str_ci(obj: &Value, keys: &[&str]) -> String {
    get_ci(obj, keys)
        .and_then(|v| match v {
            Value::String(s) => Some(s.trim().to_string()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

fn as_i64_ci(obj: &Value, keys: &[&str]) -> i64 {
    get_ci(obj, keys)
        .and_then(|v| match v {
            Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
            Value::String(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        })
        .unwrap_or(0)
}

fn as_f64_ci(obj: &Value, keys: &[&str]) -> Option<f64> {
    get_ci(obj, keys).and_then(|v| match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    })
}

fn as_bool_ci(obj: &Value, keys: &[&str]) -> bool {
    get_ci(obj, keys)
        .and_then(|v| match v {
            Value::Bool(b) => Some(*b),
            Value::Number(n) => Some(n.as_i64().unwrap_or(0) != 0),
            Value::String(s) => match s.trim().to_lowercase().as_str() {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or(false)
}

pub fn parse_auth_token(json_str: &str) -> TluResult<AuthToken> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    if let Some(err) = val.get("error").and_then(Value::as_str) {
        let desc = val
            .get("error_description")
            .and_then(Value::as_str)
            .unwrap_or(err);
        if desc.to_lowercase().contains("bad credentials") || err == "invalid_grant" {
            return Err(TluError::InvalidCredentials);
        }
        return Err(TluError::Server {
            status: 400,
            message: desc.to_string(),
        });
    }

    let access_token = as_str_ci(&val, &["access_token"]);
    if access_token.is_empty() {
        return Err(TluError::Parse(
            "Không nhận được access_token từ hệ thống".to_string(),
        ));
    }

    Ok(AuthToken {
        access_token,
        token_type: {
            let t = as_str_ci(&val, &["token_type"]);
            if t.is_empty() {
                "Bearer".to_string()
            } else {
                t
            }
        },
        refresh_token: get_ci(&val, &["refresh_token"])
            .and_then(Value::as_str)
            .map(ToString::to_string),
        expires_in: as_i64_ci(&val, &["expires_in"]),
        scope: get_ci(&val, &["scope"])
            .and_then(Value::as_str)
            .map(ToString::to_string),
        raw_json: json_str.to_string(),
    })
}

pub fn parse_current_user(json_str: &str) -> TluResult<StudentUser> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let person = get_ci(&val, &["person", "Person"]);
    let person_id = person
        .map(|p| as_i64_ci(p, &["id", "Id"]))
        .filter(|&id| id != 0)
        .unwrap_or_else(|| as_i64_ci(&val, &["id", "Id"]));

    let class_name = get_ci(&val, &["enrollmentClass", "EnrollmentClass"])
        .or_else(|| person.and_then(|p| get_ci(p, &["enrollmentClass", "EnrollmentClass"])))
        .map(|c| as_str_ci(c, &["className", "classCode", "name"]))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let direct = as_str_ci(&val, &["className", "classCode"]);
            if !direct.is_empty() {
                Some(direct)
            } else {
                person
                    .map(|p| as_str_ci(p, &["className", "classCode"]))
                    .filter(|s| !s.is_empty())
            }
        })
        .unwrap_or_default();

    Ok(StudentUser {
        person_id,
        student_code: as_str_ci(&val, &["username", "studentCode"]),
        full_name: as_str_ci(&val, &["displayName", "fullName"]),
        class_name,
        email: as_str_ci(&val, &["email"]),
    })
}

fn parse_register_periods_array(val: &Value) -> Vec<RegisterPeriod> {
    let Some(arr) = get_ci(val, &["semesterRegisterPeriods", "SemesterRegisterPeriods"])
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    arr.iter()
        .map(|item| RegisterPeriod {
            id: as_i64_ci(item, &["id", "Id"]),
            name: as_str_ci(item, &["name", "Name"]),
            start_register_time: as_i64_ci(item, &["startRegisterTime", "StartRegisterTime"]),
            end_register_time: as_i64_ci(item, &["endRegisterTime", "EndRegisterTime"]),
            end_unregister_time: as_i64_ci(item, &["endUnRegisterTime", "EndUnRegisterTime"]),
            start_register_time_string: as_str_ci(
                item,
                &["startRegisterTimeString", "StartRegisterTimeString"],
            ),
            end_register_time_string: as_str_ci(
                item,
                &["endRegisterTimeString", "EndRegisterTimeString"],
            ),
            end_unregister_time_string: as_str_ci(
                item,
                &["endUnRegisterTimeString", "EndUnRegisterTimeString"],
            ),
        })
        .filter(|p| p.id != 0)
        .collect()
}

fn parse_semester_value(val: &Value) -> Semester {
    Semester {
        id: as_i64_ci(val, &["id", "Id"]),
        semester_code: as_str_ci(val, &["semesterCode", "SemesterCode"]),
        semester_name: as_str_ci(val, &["semesterName", "SemesterName"]),
        start_date: as_i64_ci(val, &["startDate", "StartDate"]),
        end_date: as_i64_ci(val, &["endDate", "EndDate"]),
        is_current: as_bool_ci(val, &["isCurrent", "IsCurrent"]),
        ordinal_numbers: as_i64_ci(val, &["ordinalNumbers", "OrdinalNumbers"]) as i32,
        register_periods: parse_register_periods_array(val),
    }
}

pub fn parse_semester(json_str: &str) -> TluResult<Semester> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    Ok(parse_semester_value(&val))
}

pub fn parse_school_years(json_str: &str) -> TluResult<Vec<SchoolYear>> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let items = val
        .get("content")
        .and_then(Value::as_array)
        .or_else(|| val.as_array())
        .ok_or_else(|| TluError::Parse("Danh sách năm học không hợp lệ".to_string()))?;

    let mut years: Vec<SchoolYear> = items
        .iter()
        .map(|y| {
            let semesters = y
                .get("semesters")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().map(parse_semester_value).collect())
                .unwrap_or_default();
            SchoolYear {
                id: as_i64_ci(y, &["id"]),
                name: as_str_ci(y, &["name"]),
                code: as_str_ci(y, &["code"]),
                year: as_i64_ci(y, &["year"]) as i32,
                current: as_bool_ci(y, &["current"]),
                semesters,
            }
        })
        .collect();

    years.sort_by(|a, b| b.year.cmp(&a.year).then_with(|| b.id.cmp(&a.id)));
    Ok(years)
}

pub fn parse_course_hours(json_str: &str) -> TluResult<Vec<CourseHour>> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let items = val
        .get("content")
        .and_then(Value::as_array)
        .or_else(|| val.as_array())
        .ok_or_else(|| TluError::Parse("Danh sách tiết học không hợp lệ".to_string()))?;

    let mut hours: Vec<CourseHour> = items
        .iter()
        .map(|h| {
            let id = as_i64_ci(h, &["id"]);
            let idx = as_i64_ci(h, &["indexNumber", "index_number"]);
            CourseHour {
                id,
                index_number: if idx > 0 { idx as u8 } else { id as u8 },
                name: as_str_ci(h, &["name"]),
                start_string: as_str_ci(h, &["startString"]),
                end_string: as_str_ci(h, &["endString"]),
            }
        })
        .filter(|h| h.index_number > 0)
        .collect();

    hours.sort_by_key(|h| h.index_number);
    Ok(hours)
}

fn parse_timetable_slot(item: &Value) -> TimetableSlot {
    let start_hour_obj = get_ci(item, &["startHour", "StartHour"]);
    let end_hour_obj = get_ci(item, &["endHour", "EndHour"]);

    let (start_hour, start_hour_id) = match start_hour_obj {
        Some(obj) if obj.is_object() => {
            let id = as_i64_ci(obj, &["id", "Id"]);
            let idx = as_i64_ci(obj, &["indexNumber", "IndexNumber"]);
            ((if idx > 0 { idx } else { id }) as u8, id)
        }
        _ => {
            let t = as_i64_ci(item, &["startTime", "startHour"]);
            (t as u8, t)
        }
    };

    let (end_hour, end_hour_id) = match end_hour_obj {
        Some(obj) if obj.is_object() => {
            let id = as_i64_ci(obj, &["id", "Id"]);
            let idx = as_i64_ci(obj, &["indexNumber", "IndexNumber"]);
            ((if idx > 0 { idx } else { id }) as u8, id)
        }
        _ => {
            let t = as_i64_ci(item, &["endTime", "endHour"]);
            (t as u8, t)
        }
    };

    let mut room_name = as_str_ci(item, &["roomName", "RoomName"]);
    let mut building_name = String::new();
    if let Some(room_obj) = get_ci(item, &["room", "Room"]) {
        if room_obj.is_object() {
            if room_name.is_empty() {
                room_name = as_str_ci(room_obj, &["name", "code"]);
            }
            if let Some(b) = get_ci(room_obj, &["building", "Building"]) {
                building_name = as_str_ci(b, &["name", "code"]);
            }
        }
    }
    if building_name.is_empty() {
        if let Some(b) = get_ci(item, &["building", "Building"]) {
            building_name = if b.is_object() {
                as_str_ci(b, &["name", "code"])
            } else {
                b.as_str().unwrap_or_default().to_string()
            };
        }
    }

    let mut teacher_name = as_str_ci(item, &["teacherName", "TeacherName"]);
    if teacher_name.is_empty() {
        if let Some(t) = get_ci(item, &["teacher", "Teacher"]) {
            teacher_name = as_str_ci(t, &["displayName", "name"]);
        }
    }

    TimetableSlot {
        id: as_i64_ci(item, &["id", "Id"]),
        day_of_week: as_i64_ci(item, &["weekIndex", "WeekIndex", "dayOfWeek"]) as u8,
        from_week: as_i64_ci(item, &["fromWeek", "FromWeek"]) as u8,
        to_week: as_i64_ci(item, &["toWeek", "ToWeek"]) as u8,
        start_date: as_i64_ci(item, &["startDate", "StartDate"]),
        end_date: as_i64_ci(item, &["endDate", "EndDate"]),
        start_hour,
        end_hour,
        start_hour_id,
        end_hour_id,
        room_name,
        building_name,
        teacher_name,
    }
}

pub fn parse_enrolled_courses(json_str: &str) -> TluResult<Vec<EnrolledCourse>> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let arr = val
        .as_array()
        .ok_or_else(|| TluError::Parse("Danh sách môn học không phải mảng JSON".to_string()))?;

    let mut courses = Vec::with_capacity(arr.len());
    for item in arr {
        let cs = get_ci(item, &["courseSubject", "CourseSubject"]);
        let subject_name = {
            let n = as_str_ci(item, &["subjectName", "courseName"]);
            if !n.is_empty() {
                n
            } else {
                cs.map(|c| as_str_ci(c, &["displayName", "shortCode"]))
                    .unwrap_or_default()
            }
        };
        let subject_code = as_str_ci(item, &["subjectCode", "courseCode"]);
        let credits = as_i64_ci(item, &["numberOfCredit", "credits"]) as u8;
        let status = as_str_ci(item, &["status"]);

        let (class_code, class_name, lecturer_name, lecturer_email, timetables) = match cs {
            Some(c) => {
                let class_code = as_str_ci(c, &["classCode", "code", "shortCode"]);
                let class_name = as_str_ci(c, &["className", "displayName"]);
                let (lec_name, lec_email) = match get_ci(c, &["lecturer", "teacher"]) {
                    Some(l) => (
                        as_str_ci(l, &["displayName", "name"]),
                        as_str_ci(l, &["email"]),
                    ),
                    None => (String::new(), String::new()),
                };
                let tts = get_ci(c, &["timetables", "Timetables"])
                    .and_then(Value::as_array)
                    .map(|list| list.iter().map(parse_timetable_slot).collect())
                    .unwrap_or_default();
                (class_code, class_name, lec_name, lec_email, tts)
            }
            None => (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                Vec::new(),
            ),
        };

        courses.push(EnrolledCourse {
            id: as_i64_ci(item, &["id"]),
            subject_name,
            subject_code,
            credits,
            class_code,
            class_name,
            lecturer_name,
            lecturer_email,
            status,
            timetables,
        });
    }

    Ok(courses)
}

pub fn parse_exam_periods(json_str: &str) -> TluResult<Vec<ExamPeriod>> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let arr = val
        .as_array()
        .ok_or_else(|| TluError::Parse("Danh sách đợt thi không hợp lệ".to_string()))?;

    Ok(arr
        .iter()
        .map(|item| ExamPeriod {
            id: as_i64_ci(item, &["id"]),
            exam_period_code: as_str_ci(item, &["examPeriodCode", "code"]),
            name: as_str_ci(item, &["name"]),
            start_date: as_i64_ci(item, &["startDate"]),
            end_date: as_i64_ci(item, &["endDate"]),
            number_of_exam_days: as_i64_ci(item, &["numberOfExamDays"]) as i32,
        })
        .collect())
}

pub fn parse_exam_rooms(json_str: &str, round: u8) -> TluResult<Vec<ExamRoom>> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let arr = val
        .as_array()
        .ok_or_else(|| TluError::Parse("Danh sách phòng thi không hợp lệ".to_string()))?;

    let mut rooms: Vec<ExamRoom> = arr
        .iter()
        .map(|item| {
            let exam_room = get_ci(item, &["examRoom", "ExamRoom"]);
            let exam_date = exam_room
                .map(|r| as_i64_ci(r, &["examDate"]))
                .unwrap_or(0);
            let start_hour_string = exam_room
                .and_then(|r| get_ci(r, &["startHour", "examHour"]))
                .map(|h| as_str_ci(h, &["startString", "name"]))
                .unwrap_or_default();
            let room_code = exam_room
                .map(|r| as_str_ci(r, &["roomCode"]))
                .unwrap_or_default();
            let (room_name, building_name) = match exam_room.and_then(|r| get_ci(r, &["room"])) {
                Some(r) => (
                    as_str_ci(r, &["name", "code"]),
                    get_ci(r, &["building"])
                        .map(|b| as_str_ci(b, &["name", "code"]))
                        .unwrap_or_default(),
                ),
                None => (String::new(), String::new()),
            };
            let exam_method = exam_room
                .and_then(|r| get_ci(r, &["examMethod"]))
                .map(|m| as_str_ci(m, &["name"]))
                .unwrap_or_default();
            let notes = exam_room
                .map(|r| as_str_ci(r, &["notes"]))
                .unwrap_or_default();
            let expected_students = exam_room
                .map(|r| as_i64_ci(r, &["numberExpectedStudent"]) as i32)
                .unwrap_or(0);

            ExamRoom {
                id: as_i64_ci(item, &["id"]),
                subject_name: as_str_ci(item, &["subjectName"]),
                exam_period_code: as_str_ci(item, &["examPeriodCode"]),
                exam_code: as_str_ci(item, &["examCode"]),
                student_code: as_str_ci(item, &["studentCode"]),
                exam_date,
                start_hour_string,
                room_code,
                room_name,
                building_name,
                exam_method,
                notes,
                expected_students,
                round,
            }
        })
        .collect();

    rooms.sort_by_key(|r| (r.exam_date, r.start_hour_string.clone()));
    Ok(rooms)
}

pub fn parse_tuition(json_str: &str) -> TluResult<TuitionSummary> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;

    let parse_items = |arr: Option<&Vec<Value>>, is_pending: bool| -> Vec<TuitionItem> {
        let Some(list) = arr else {
            return Vec::new();
        };
        list.iter()
            .map(|dto| {
                let semester_name = get_ci(dto, &["semester"])
                    .map(|s| as_str_ci(s, &["semesterName"]))
                    .unwrap_or_default();
                let period_name = get_ci(dto, &["registerPeriod"])
                    .map(|p| as_str_ci(p, &["name"]))
                    .unwrap_or_default();
                let details = get_ci(dto, &["details"])
                    .and_then(Value::as_array)
                    .map(|ds| {
                        ds.iter()
                            .map(|d| {
                                let fee_name = get_ci(d, &["feeItem"])
                                    .map(|f| as_str_ci(f, &["name"]))
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| "Học phí".to_string());
                                let raw_note = as_str_ci(d, &["note"]);
                                let note = if !raw_note.is_empty() {
                                    raw_note
                                } else {
                                    get_ci(d, &["courseSubject"])
                                        .map(|cs| {
                                            let dn = as_str_ci(cs, &["displayName"]);
                                            if !dn.is_empty() {
                                                dn
                                            } else {
                                                get_ci(cs, &["subject"])
                                                    .map(|s| as_str_ci(s, &["subjectName"]))
                                                    .unwrap_or_default()
                                            }
                                        })
                                        .filter(|s| !s.is_empty())
                                        .or_else(|| {
                                            get_ci(d, &["subject"])
                                                .map(|s| as_str_ci(s, &["subjectName"]))
                                                .filter(|s| !s.is_empty())
                                        })
                                        .unwrap_or_default()
                                };
                                TuitionDetail {
                                    fee_name,
                                    amount: as_f64_ci(d, &["amount"]).unwrap_or(0.0),
                                    total_amount: as_f64_ci(d, &["totalAmount"]).unwrap_or(0.0),
                                    note,
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                TuitionItem {
                    id: as_i64_ci(dto, &["id"]),
                    semester_name,
                    period_name,
                    amount: as_f64_ci(dto, &["amount"]).unwrap_or(0.0),
                    amount_paid: as_f64_ci(dto, &["amountReceived"]).unwrap_or(0.0),
                    note: as_str_ci(dto, &["note"]),
                    is_complete: as_bool_ci(dto, &["isComplete"]),
                    is_pending,
                    details,
                }
            })
            .collect()
    };

    let mut items = parse_items(
        get_ci(&val, &["receiveAbleDtos"]).and_then(Value::as_array),
        false,
    );
    items.extend(parse_items(
        get_ci(&val, &["receiveAbleNotCompleteDtos"]).and_then(Value::as_array),
        true,
    ));

    Ok(TuitionSummary {
        total_payable: as_f64_ci(&val, &["totalReceiveAble"]).unwrap_or(0.0),
        total_paid: as_f64_ci(&val, &["totalReceived"]).unwrap_or(0.0),
        remaining_amount: as_f64_ci(&val, &["differenceAmount"]).unwrap_or(0.0),
        items,
    })
}

pub fn parse_student_marks(json_str: &str) -> TluResult<Vec<StudentMark>> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let arr = val
        .as_array()
        .ok_or_else(|| TluError::Parse("Danh sách điểm không hợp lệ".to_string()))?;

    let mut marks = Vec::with_capacity(arr.len());
    for item in arr {
        let subject = get_ci(item, &["subject"]);
        let semester = get_ci(item, &["semester"]);

        let subject_code = subject
            .map(|s| as_str_ci(s, &["subjectCode"]))
            .unwrap_or_else(|| as_str_ci(item, &["subjectCode"]));
        let subject_name = subject
            .map(|s| as_str_ci(s, &["subjectName"]))
            .unwrap_or_else(|| as_str_ci(item, &["subjectName"]));
        let credits = subject
            .map(|s| as_i64_ci(s, &["numberOfCredit"]) as u8)
            .unwrap_or_else(|| as_i64_ci(item, &["numberOfCredit", "credits"]) as u8);
        let is_calculate_mark = subject
            .and_then(|s| get_ci(s, &["isCalculateMark"]))
            .map(|v| v.as_bool().unwrap_or(true))
            .unwrap_or(true);

        let semester_id = semester.map(|s| as_i64_ci(s, &["id"])).unwrap_or(0);
        let semester_code = semester
            .map(|s| as_str_ci(s, &["semesterCode"]))
            .unwrap_or_default();
        let semester_name = semester
            .map(|s| as_str_ci(s, &["semesterName"]))
            .unwrap_or_default();

        marks.push(StudentMark {
            subject_code,
            subject_name,
            credits,
            mark: as_f64_ci(item, &["mark"]),
            mark_qt: as_f64_ci(item, &["markQT"]),
            mark_thi: as_f64_ci(item, &["markTHI"]),
            char_mark: as_str_ci(item, &["charMark"]),
            study_time: as_i64_ci(item, &["studyTime"]) as i32,
            exam_round: as_i64_ci(item, &["examRound"]) as i32,
            is_calculate_mark,
            semester_id,
            semester_code,
            semester_name,
        });
    }

    Ok(marks)
}

pub fn parse_registration_data(
    period_id: i64,
    json_str: &str,
) -> TluResult<RegistrationPeriodData> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let view_obj = get_ci(
        &val,
        &["courseRegisterViewObject", "CourseRegisterViewObject"],
    )
    .ok_or_else(|| {
        let msg = extract_server_message(json_str)
            .unwrap_or_else(|| "Đợt đăng ký hiện chưa mở hoặc không có dữ liệu.".to_string());
        TluError::Parse(msg)
    })?;

    let start_date = get_ci(view_obj, &["startDate", "StartDate"]).and_then(Value::as_i64);
    let end_date = get_ci(view_obj, &["endDate", "EndDate"]).and_then(Value::as_i64);

    let list_subjects = get_ci(
        view_obj,
        &["listSubjectRegistrationDtos", "ListSubjectRegistrationDtos"],
    )
    .and_then(Value::as_array)
    .cloned()
    .unwrap_or_default();

    let mut subjects = Vec::with_capacity(list_subjects.len());
    for s_item in &list_subjects {
        let subject_name = as_str_ci(s_item, &["subjectName", "SubjectName"]);
        let mut credits =
            as_i64_ci(s_item, &["numberOfCredit", "NumberOfCredit", "credits", "Credits"]) as u8;

        let class_arr = get_ci(s_item, &["courseSubjectDtos", "CourseSubjectDtos"])
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut classes = Vec::with_capacity(class_arr.len());
        for c_item in class_arr {
            let c_credits =
                as_i64_ci(&c_item, &["numberOfCredit", "NumberOfCredit", "credits"]) as u8;
            if credits == 0 && c_credits > 0 {
                credits = c_credits;
            }

            let timetables = get_ci(&c_item, &["timetables", "Timetables"])
                .and_then(Value::as_array)
                .map(|arr| arr.iter().map(parse_timetable_slot).collect())
                .unwrap_or_default();

            let max_student = as_i64_ci(&c_item, &["maxStudent", "MaxStudent"]) as i32;
            let number_student = as_i64_ci(&c_item, &["numberStudent", "NumberStudent"]) as i32;
            let is_full = as_bool_ci(&c_item, &["isFullClass", "IsFullClass"])
                || (max_student > 0 && number_student >= max_student);

            classes.push(RegistrationClass {
                id: as_i64_ci(&c_item, &["id", "Id"]),
                code: as_str_ci(&c_item, &["code", "Code"]),
                display_code: as_str_ci(&c_item, &["displayCode", "DisplayCode"]),
                subject_id: as_i64_ci(&c_item, &["subjectId", "SubjectId"]),
                subject_name: subject_name.clone(),
                credits: if c_credits > 0 { c_credits } else { credits },
                max_student,
                number_student,
                is_selected: as_bool_ci(&c_item, &["isSelected", "IsSelected"]),
                is_full,
                is_overlap_server: as_bool_ci(&c_item, &["isOvelapTime", "IsOvelapTime"]),
                status: as_str_ci(&c_item, &["status", "Status"]),
                timetables,
                raw_json: c_item,
            });
        }

        subjects.push(SubjectRegistrationGroup {
            subject_name,
            credits,
            classes,
        });
    }

    Ok(RegistrationPeriodData {
        period_id,
        start_date,
        end_date,
        subjects,
    })
}

pub fn parse_registration_action(json_str: &str) -> TluResult<RegistrationActionResult> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let status = as_i64_ci(&val, &["status", "Status"]) as i32;
    let message = as_str_ci(&val, &["message", "Message"]);
    let success = status == 0 || as_bool_ci(&val, &["success", "Success"]);

    Ok(RegistrationActionResult {
        status,
        message: if message.is_empty() {
            if success {
                "Thao tác thành công".to_string()
            } else {
                format!("Thất bại (mã {status})")
            }
        } else {
            message
        },
        success,
    })
}

/// Flatten all semesters from school years, deduplicated and ordered newest-first.
pub fn flatten_semesters(school_years: &[SchoolYear]) -> Vec<Semester> {
    let mut map: HashMap<i64, Semester> = HashMap::new();
    for sy in school_years {
        for sem in &sy.semesters {
            map.entry(sem.id).or_insert_with(|| sem.clone());
        }
    }
    let mut list: Vec<Semester> = map.into_values().collect();
    list.sort_by(|a, b| b.start_date.cmp(&a.start_date).then_with(|| b.id.cmp(&a.id)));
    list
}

pub fn parse_program_info_from_summary(json_str: &str) -> TluResult<ProgramInfo> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let root = val
        .as_array()
        .and_then(|arr| arr.first())
        .unwrap_or(&val);

    let student = get_ci(root, &["student"]).unwrap_or(root);
    let enrollment = get_ci(student, &["enrollmentClass"])
        .or_else(|| get_ci(root, &["enrollmentClassDto", "enrollmentClass"]));

    let program_from_enrollment = enrollment.and_then(|e| get_ci(e, &["program"]));
    let program_from_list = get_ci(student, &["programs"])
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|p| get_ci(p, &["program"]));
    let program = program_from_enrollment.or(program_from_list);

    let program_id = program
        .map(|p| as_i64_ci(p, &["id"]))
        .filter(|&id| id > 0)
        .unwrap_or(0);

    Ok(ProgramInfo {
        program_id,
        program_name: program
            .map(|p| as_str_ci(p, &["name", "code"]))
            .unwrap_or_default(),
        class_code: enrollment
            .map(|e| as_str_ci(e, &["classCode", "className"]))
            .unwrap_or_default(),
        speciality_name: enrollment
            .and_then(|e| get_ci(e, &["speciality"]))
            .map(|s| as_str_ci(s, &["name"]))
            .unwrap_or_default(),
        department_name: enrollment
            .and_then(|e| get_ci(e, &["department"]))
            .map(|d| as_str_ci(d, &["name"]))
            .unwrap_or_default(),
        course_year: enrollment
            .and_then(|e| get_ci(e, &["courseyear", "courseYear"]))
            .map(|c| as_str_ci(c, &["name"]))
            .unwrap_or_default(),
    })
}

pub fn parse_program_info_from_student(json_str: &str) -> TluResult<ProgramInfo> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let program = get_ci(&val, &["programs"])
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|p| get_ci(p, &["program"]));
    let enrollment = get_ci(&val, &["enrollmentClass"]);

    let program_id = program
        .map(|p| as_i64_ci(p, &["id"]))
        .or_else(|| {
            enrollment
                .and_then(|e| get_ci(e, &["program"]))
                .map(|p| as_i64_ci(p, &["id"]))
        })
        .unwrap_or(0);

    Ok(ProgramInfo {
        program_id,
        program_name: program
            .map(|p| as_str_ci(p, &["name", "code"]))
            .unwrap_or_default(),
        class_code: enrollment
            .map(|e| as_str_ci(e, &["classCode", "className"]))
            .unwrap_or_default(),
        speciality_name: enrollment
            .and_then(|e| get_ci(e, &["speciality"]))
            .map(|s| as_str_ci(s, &["name"]))
            .unwrap_or_default(),
        department_name: enrollment
            .and_then(|e| get_ci(e, &["department"]))
            .map(|d| as_str_ci(d, &["name"]))
            .unwrap_or_default(),
        course_year: enrollment
            .and_then(|e| get_ci(e, &["courseyear", "courseYear"]))
            .map(|c| as_str_ci(c, &["name"]))
            .unwrap_or_default(),
    })
}

fn parse_education_block_value(item: &Value) -> EducationBlock {
    let display_name = as_str_ci(item, &["displayName", "blockName", "name"]);
    let excluded = is_excluded_gpa_block_name(&display_name);

    // Index student marks already attached to this block (if present)
    let mut mark_by_code: HashMap<String, (String, Option<f64>, bool, bool)> = HashMap::new();
    if let Some(m_arr) = get_ci(item, &["listStudentSubjectMark"]).and_then(Value::as_array) {
        for m in m_arr {
            let code = get_ci(m, &["subject"])
                .map(|s| as_str_ci(s, &["subjectCode"]))
                .unwrap_or_default()
                .to_uppercase();
            if code.is_empty() {
                continue;
            }
            let char_mark = as_str_ci(m, &["charMark"]);
            let mark_4 = as_f64_ci(m, &["mark4"]);
            let result = as_i64_ci(m, &["result"]);
            let is_counted = get_ci(m, &["isCounted"])
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let passed = result > 0
                || mark_4.map(|v| v >= 1.0).unwrap_or(false)
                || (!char_mark.is_empty() && !char_mark.eq_ignore_ascii_case("F"));
            mark_by_code.insert(code, (char_mark, mark_4, passed, is_counted));
        }
    }

    let mut subjects = Vec::new();
    if let Some(ps_arr) = get_ci(item, &["listProgramSubject"]).and_then(Value::as_array) {
        for ps in ps_arr {
            let subj = get_ci(ps, &["subject"]);
            let code = subj
                .map(|s| as_str_ci(s, &["subjectCode"]))
                .unwrap_or_else(|| as_str_ci(ps, &["displaySubjectCode"]));
            let name = {
                let d = as_str_ci(ps, &["displaySubjectName"]);
                if !d.is_empty() {
                    d
                } else {
                    subj.map(|s| as_str_ci(s, &["subjectName"]))
                        .unwrap_or_default()
                }
            };
            let credits = subj
                .map(|s| as_i64_ci(s, &["numberOfCredit"]) as u8)
                .unwrap_or_else(|| as_i64_ci(ps, &["numberOfCredit", "credits"]) as u8);
            let has_mark = as_bool_ci(ps, &["hasMark"]);
            let result = as_i64_ci(ps, &["result"]);
            let block_type = as_i64_ci(ps, &["blockType"]) as i32;

            let (char_mark, mark_4, mark_passed, is_counted_flag) = mark_by_code
                .get(&code.to_uppercase())
                .cloned()
                .unwrap_or((String::new(), None, false, true));

            let passed = mark_passed || (has_mark && result > 0);
            let is_counted_in_gpa =
                !excluded && is_counted_flag && !is_excluded_gpa_subject(&code, &name);

            subjects.push(ProgramSubjectItem {
                id: as_i64_ci(ps, &["id"]),
                subject_code: code,
                subject_name: name,
                credits,
                has_mark: has_mark || !char_mark.is_empty(),
                passed,
                char_mark,
                mark_4,
                block_type,
                is_counted_in_gpa,
            });
        }
    }

    let children = get_ci(item, &["children"])
        .and_then(Value::as_array)
        .map(|arr| arr.iter().map(parse_education_block_value).collect())
        .unwrap_or_default();

    let total_credits = as_i64_ci(item, &["totalCredit", "totalCredits"]).max(0) as u32;
    let min_credits = as_i64_ci(item, &["minNumberCredit", "minCredits"]).max(0) as u32;
    let passed_credits = as_i64_ci(item, &["passedCredits"]).max(0) as u32;

    EducationBlock {
        id: as_i64_ci(item, &["id"]),
        block_type: as_i64_ci(item, &["blockType"]) as i32,
        display_name,
        passed_credits,
        total_credits: if total_credits > 0 {
            total_credits
        } else {
            min_credits
        },
        min_credits,
        is_complete: as_bool_ci(item, &["isComplete"]),
        is_excluded_from_gpa: excluded,
        subjects,
        children,
    }
}

pub fn parse_education_program_blocks(json_str: &str) -> TluResult<Vec<EducationBlock>> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let arr = val
        .get("content")
        .and_then(Value::as_array)
        .or_else(|| val.as_array())
        .ok_or_else(|| TluError::Parse("Dữ liệu chương trình đào tạo không hợp lệ".to_string()))?;

    Ok(arr.iter().map(parse_education_block_value).collect())
}

pub fn parse_flat_program_subjects(json_str: &str) -> TluResult<Vec<(String, ProgramSubjectItem)>> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| TluError::Parse(e.to_string()))?;
    let arr = val
        .get("content")
        .and_then(Value::as_array)
        .or_else(|| val.as_array())
        .ok_or_else(|| TluError::Parse("Danh sách môn CTĐT không hợp lệ".to_string()))?;

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let subj = get_ci(item, &["subject"]);
        let code = subj
            .map(|s| as_str_ci(s, &["subjectCode"]))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| as_str_ci(item, &["displaySubjectCode"]));
        let name = subj
            .map(|s| as_str_ci(s, &["subjectName"]))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| as_str_ci(item, &["displaySubjectName"]));
        let credits = subj
            .map(|s| as_i64_ci(s, &["numberOfCredit"]) as u8)
            .unwrap_or_else(|| as_i64_ci(item, &["numberOfCredit", "credits"]) as u8);
        let block_name = get_ci(item, &["knowledgeProgram"])
            .and_then(|kp| get_ci(kp, &["knowledgeBlock"]))
            .map(|kb| as_str_ci(kb, &["name"]))
            .unwrap_or_default();

        let is_counted_in_gpa =
            !is_excluded_gpa_block_name(&block_name) && !is_excluded_gpa_subject(&code, &name);

        out.push((
            block_name,
            ProgramSubjectItem {
                id: as_i64_ci(item, &["id"]),
                subject_code: code,
                subject_name: name,
                credits,
                has_mark: false,
                passed: false,
                char_mark: String::new(),
                mark_4: None,
                block_type: as_i64_ci(item, &["subjectType"]) as i32,
                is_counted_in_gpa,
            },
        ));
    }

    Ok(out)
}

