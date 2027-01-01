use std::collections::HashMap;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, COOKIE, ORIGIN, REFERER, SET_COOKIE};
use reqwest::redirect::Policy;
use serde_json::Value;

use crate::error::{TluError, TluResult};
use crate::models::{
    AuthToken, CourseHour, EducationProgramProgress, EnrolledCourse, ExamPeriod, ExamRoom,
    LoginChallenge, RegistrationActionResult, RegistrationClass, RegistrationPeriodData, Semester,
    StudentMark, StudentUser, SubjectRegistrationGroup, TuitionSummary,
};
use crate::sv_portal::{
    extract_student_class_from_html, is_default_class_for_student, parse_asc_action_json,
    parse_class_detail_slots_html, parse_ctk_blocks_from_html, parse_ctk_id_str,
    parse_grades_from_html, parse_login_error_from_html, parse_open_classes_html,
    parse_profile_from_html, parse_registered_classes_html, parse_registration_subjects_html,
    parse_schedule_and_exams_from_progress_html, parse_schedule_and_exams_from_weekly_html,
    parse_semesters_from_select, parse_tuition_from_kendo_json, parse_verification_token,
    pmt_encrypt_password, vn_today_epoch_ms,
};

/// Default base URL for Thuy Loi University's student portal (`sv.tlu.edu.vn` — ASC / PMT-EMS).
pub const DEFAULT_TLU_BASE_URL: &str = "https://sv.tlu.edu.vn";

const MOBILE_UA: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";

fn build_http_client(timeout_secs: u64, connect_secs: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(connect_secs))
        .redirect(Policy::none())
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

/// Async HTTP client for calling `https://sv.tlu.edu.vn` (ASC / PMT-EMS) directly from Rust/iOS.
#[derive(Debug, Clone)]
pub struct TluClient {
    base_url: String,
    http: reqwest::Client,
    fast_http: reqwest::Client,
    cookies: HashMap<String, String>,
    token: Option<AuthToken>,
    detected_class_name: String,
}

impl Default for TluClient {
    fn default() -> Self {
        Self::new(DEFAULT_TLU_BASE_URL)
    }
}

impl TluClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let raw = base_url.into();
        let cleaned = raw.trim().trim_end_matches('/').to_string();
        let host = if cleaned.is_empty() || cleaned.contains("sinhvien1.tlu.edu.vn") {
            DEFAULT_TLU_BASE_URL.to_string()
        } else {
            cleaned
        };
        Self {
            base_url: host,
            http: build_http_client(25, 12),
            fast_http: build_http_client(12, 6),
            cookies: HashMap::new(),
            token: None,
            detected_class_name: String::new(),
        }
    }

    pub fn detected_class_name(&self) -> &str {
        &self.detected_class_name
    }

    pub fn with_token(base_url: impl Into<String>, token: AuthToken) -> Self {
        let mut client = Self::new(base_url);
        client.set_token(token);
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
        self.cookies = parse_cookie_header_string(&token.access_token);
        self.token = Some(token);
    }

    pub fn clear_token(&mut self) {
        self.token = None;
        self.detected_class_name.clear();
        self.cookies.clear();
    }

    fn cookie_header_string(&self) -> String {
        let mut pairs: Vec<String> = self
            .cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        pairs.sort();
        pairs.join("; ")
    }

    fn absorb_cookies(&mut self, headers: &HeaderMap) {
        for val in headers.get_all(SET_COOKIE) {
            if let Ok(s) = val.to_str() {
                if let Some(first) = s.split(';').next() {
                    if let Some((k, v)) = first.split_once('=') {
                        let key = k.trim();
                        if !key.is_empty() {
                            self.cookies.insert(key.to_string(), v.trim().to_string());
                        }
                    }
                }
            }
        }
    }

    fn build_headers(&self, ajax: bool) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            ACCEPT,
            HeaderValue::from_static(if ajax {
                "application/json, text/html, */*; q=0.01"
            } else {
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"
            }),
        );
        if ajax {
            headers.insert("X-Requested-With", HeaderValue::from_static("XMLHttpRequest"));
        }
        if let Ok(origin) = HeaderValue::from_str(&self.base_url) {
            headers.insert(ORIGIN, origin);
        }
        if let Ok(referer) = HeaderValue::from_str(&format!("{}/", self.base_url)) {
            headers.insert(REFERER, referer);
        }
        let cookie_str = self.cookie_header_string();
        if !cookie_str.is_empty() {
            if let Ok(v) = HeaderValue::from_str(&cookie_str) {
                headers.insert(COOKIE, v);
            }
        }
        headers
    }

    fn current_auth_token(&self) -> AuthToken {
        AuthToken {
            access_token: self.cookie_header_string(),
            token_type: "Cookie".to_string(),
            refresh_token: None,
            expires_in: 0,
            scope: None,
            raw_json: String::new(),
        }
    }

    /// Step 1 of `sv.tlu.edu.vn` login:
    /// Load `/sinh-vien-dang-nhap.html` to initialize session cookie + `__RequestVerificationToken`,
    /// then download `/WebCommon/GetCaptcha` using the same session cookie.
    pub async fn prepare_login_challenge(&mut self) -> TluResult<LoginChallenge> {
        self.cookies.clear();
        let login_url = format!("{}/sinh-vien-dang-nhap.html", self.base_url);
        let started = std::time::Instant::now();
        let resp = self
            .http
            .get(&login_url)
            .headers(self.build_headers(false))
            .send()
            .await
            .map_err(|e| TluError::Network(format_reqwest_error(&e)))?;
        self.absorb_cookies(resp.headers());
        let status = resp.status();
        let html = resp
            .text()
            .await
            .map_err(|e| TluError::Network(format_reqwest_error(&e)))?;
        let ms = started.elapsed().as_millis();

        if !status.is_success() {
            let msg = summarize_error_body(status.as_u16(), &html);
            crate::logger::log_error(
                crate::logger::LogCategory::Auth,
                format!("Tải trang đăng nhập thất bại HTTP {} ({ms}ms)", status.as_u16()),
                &msg,
            );
            return Err(TluError::Server {
                status: status.as_u16(),
                message: msg,
            });
        }

        let verification_token = parse_verification_token(&html).unwrap_or_default();

        // Fetch CAPTCHA image bound to this exact ASP.NET_SessionId cookie
        let rand_seed = chrono::Utc::now().timestamp_millis();
        let captcha_url = format!("{}/WebCommon/GetCaptcha?r={rand_seed}", self.base_url);
        let cap_resp = self
            .http
            .get(&captcha_url)
            .headers(self.build_headers(false))
            .send()
            .await
            .map_err(|e| TluError::Network(format_reqwest_error(&e)))?;
        self.absorb_cookies(cap_resp.headers());
        let content_type = cap_resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/png")
            .split(';')
            .next()
            .unwrap_or("image/png")
            .to_string();
        let bytes = cap_resp
            .bytes()
            .await
            .map_err(|e| TluError::Network(format_reqwest_error(&e)))?;
        let b64 = BASE64.encode(&bytes);
        let captcha_data_uri = format!("data:{content_type};base64,{b64}");

        crate::logger::log_info(
            crate::logger::LogCategory::Auth,
            format!("Đã tải mã xác thực từ {} ({ms}ms)", self.base_url),
            "",
        );

        Ok(LoginChallenge {
            captcha_data_uri,
            verification_token,
        })
    }

    /// Step 2 of `sv.tlu.edu.vn` login:
    /// Fetch `/Common/GetPrivateKey?salt=<MSV>`, encrypt password via PBKDF2-SHA1 + AES-128-CBC,
    /// and `POST /sinh-vien-dang-nhap.html` with the user-entered CAPTCHA.
    pub async fn login_with_captcha(
        &mut self,
        username: &str,
        password: &str,
        captcha: &str,
        verification_token: &str,
    ) -> TluResult<AuthToken> {
        let user_trim = username.trim();
        let cap_trim = captcha.trim();
        if user_trim.is_empty() || password.is_empty() {
            return Err(TluError::InvalidCredentials);
        }
        if cap_trim.is_empty() {
            return Err(TluError::Server {
                status: 400,
                message: "Vui lòng nhập mã xác thực (CAPTCHA).".to_string(),
            });
        }

        let started = std::time::Instant::now();
        crate::logger::log_info(
            crate::logger::LogCategory::Auth,
            format!("Đăng nhập POST {}/sinh-vien-dang-nhap.html", self.base_url),
            "",
        );

        // 1. Fetch per-user private key salt
        let key_url = format!(
            "{}/Common/GetPrivateKey?salt={}",
            self.base_url,
            urlencoding::encode(user_trim)
        );
        let key_resp = self
            .fast_http
            .get(&key_url)
            .headers(self.build_headers(true))
            .send()
            .await
            .map_err(|e| TluError::Network(format_reqwest_error(&e)))?;
        self.absorb_cookies(key_resp.headers());
        if !key_resp.status().is_success() {
            let st = key_resp.status().as_u16();
            let body = key_resp.text().await.unwrap_or_default();
            return Err(TluError::Server {
                status: st,
                message: summarize_error_body(st, &body),
            });
        }
        let private_key = key_resp
            .text()
            .await
            .map_err(|e| TluError::Network(format_reqwest_error(&e)))?
            .trim()
            .trim_matches('"')
            .to_string();

        // 2. Encrypt password identically to PMTEncryptData
        let encrypted_pw = pmt_encrypt_password(password, &private_key);

        // 3. Submit ASP.NET MVC login form
        let form = [
            ("__RequestVerificationToken", verification_token),
            ("UserName", user_trim),
            ("Password", encrypted_pw.as_str()),
            ("Captcha", cap_trim),
            ("SSOData", ""),
        ];
        let login_url = format!("{}/sinh-vien-dang-nhap.html", self.base_url);
        let resp = self
            .fast_http
            .post(&login_url)
            .headers(self.build_headers(true))
            .form(&form)
            .send()
            .await
            .map_err(|e| TluError::Network(format_reqwest_error(&e)))?;
        self.absorb_cookies(resp.headers());

        let status = resp.status();
        let location = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let body = resp
            .text()
            .await
            .map_err(|e| TluError::Network(format_reqwest_error(&e)))?;
        let ms = started.elapsed().as_millis();

        // Handle concurrent-session confirmation popup if ASC prompts for it
        if body.contains("ConfirmPortalSession") && !verification_token.is_empty() {
            let confirm_url = format!("{}/SinhVien/ConfirmPortalSession", self.base_url);
            if let Ok(c_resp) = self
                .fast_http
                .post(&confirm_url)
                .headers(self.build_headers(true))
                .form(&[("__RequestVerificationToken", verification_token)])
                .send()
                .await
            {
                self.absorb_cookies(c_resp.headers());
            }
        }

        if status.as_u16() >= 500 {
            let msg = summarize_error_body(status.as_u16(), &body);
            crate::logger::log_error(
                crate::logger::LogCategory::Auth,
                format!("Đăng nhập lỗi máy chủ HTTP {} ({ms}ms)", status.as_u16()),
                &msg,
            );
            return Err(TluError::Server {
                status: status.as_u16(),
                message: msg,
            });
        }

        if let Some(err_msg) = parse_login_error_from_html(&body) {
            crate::logger::log_error(
                crate::logger::LogCategory::Auth,
                format!("Đăng nhập thất bại ({ms}ms)"),
                &err_msg,
            );
            return Err(TluError::Server {
                status: 400,
                message: err_msg,
            });
        }

        if status.is_redirection()
            && (location.to_lowercase().contains("dang-nhap")
                || location.to_lowercase().contains("logout"))
        {
            return Err(TluError::InvalidCredentials);
        }

        // Verify session is genuinely authenticated by probing /lich-theo-tuan.html
        let check_res = self.get_html("/lich-theo-tuan.html").await;
        match check_res {
            Ok(_) => {
                let tok = self.current_auth_token();
                self.token = Some(tok.clone());
                crate::logger::log_info(
                    crate::logger::LogCategory::Auth,
                    format!("Đăng nhập sv.tlu.edu.vn thành công ({ms}ms)"),
                    "",
                );
                Ok(tok)
            }
            Err(TluError::SessionExpired) => {
                crate::logger::log_error(
                    crate::logger::LogCategory::Auth,
                    format!("Đăng nhập không thành công ({ms}ms)"),
                    "Sai mã sinh viên, mật khẩu hoặc mã xác thực CAPTCHA.",
                );
                Err(TluError::Server {
                    status: 401,
                    message: "Sai mã sinh viên, mật khẩu hoặc mã xác thực (CAPTCHA).".to_string(),
                })
            }
            Err(e) => Err(e),
        }
    }

    async fn get_html(&mut self, path: &str) -> TluResult<String> {
        let url = format!("{}{}", self.base_url, path);
        let started = std::time::Instant::now();
        let resp = self
            .http
            .get(&url)
            .headers(self.build_headers(false))
            .send()
            .await
            .map_err(|e| {
                let msg = format_reqwest_error(&e);
                crate::logger::log_error(
                    crate::logger::LogCategory::Api,
                    format!("GET {path} → lỗi mạng ({}ms)", started.elapsed().as_millis()),
                    &msg,
                );
                TluError::Network(msg)
            })?;
        self.absorb_cookies(resp.headers());
        self.process_response("GET", path, resp, started).await
    }

    async fn post_form(&mut self, path: &str, params: &[(&str, &str)], fast: bool) -> TluResult<String> {
        let url = format!("{}{}", self.base_url, path);
        let started = std::time::Instant::now();
        let client = if fast { &self.fast_http } else { &self.http };
        let resp = client
            .post(&url)
            .headers(self.build_headers(true))
            .form(params)
            .send()
            .await
            .map_err(|e| {
                let msg = format_reqwest_error(&e);
                crate::logger::log_error(
                    crate::logger::LogCategory::Api,
                    format!("POST {path} → lỗi mạng ({}ms)", started.elapsed().as_millis()),
                    &msg,
                );
                TluError::Network(msg)
            })?;
        self.absorb_cookies(resp.headers());
        self.process_response("POST", path, resp, started).await
    }

    async fn process_response(
        &self,
        method: &str,
        path: &str,
        resp: reqwest::Response,
        started: std::time::Instant,
    ) -> TluResult<String> {
        let status = resp.status();
        let ms = started.elapsed().as_millis();
        if status.is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if loc.to_lowercase().contains("logout") || loc.to_lowercase().contains("dang-nhap") {
                crate::logger::log_error(
                    crate::logger::LogCategory::Api,
                    format!("{method} {path} → phiên hết hạn (302 → {loc}, {ms}ms)"),
                    "",
                );
                return Err(TluError::SessionExpired);
            }
        }

        let body = resp
            .text()
            .await
            .map_err(|e| TluError::Network(format_reqwest_error(&e)))?;

        if status.as_u16() == 401 || status.as_u16() == 403 {
            crate::logger::log_error(
                crate::logger::LogCategory::Api,
                format!("{method} {path} → HTTP {} ({ms}ms)", status.as_u16()),
                "Phiên đăng nhập đã hết hạn.",
            );
            return Err(TluError::SessionExpired);
        }

        // Detect ASP.NET returning the login page inline with HTTP 200
        if body.contains("sinh-vien-dang-nhap.html") && body.contains("PMTEncryptData") {
            return Err(TluError::SessionExpired);
        }

        if !status.is_success() {
            let msg = summarize_error_body(status.as_u16(), &body);
            crate::logger::log_error(
                crate::logger::LogCategory::Api,
                format!("{method} {path} → lỗi HTTP {} ({ms}ms)", status.as_u16()),
                &msg,
            );
            return Err(TluError::Server {
                status: status.as_u16(),
                message: msg,
            });
        }

        crate::logger::log_info(
            crate::logger::LogCategory::Api,
            format!("{method} {path} → {} ({ms}ms, {}B)", status.as_u16(), body.len()),
            "",
        );
        Ok(body)
    }

    pub async fn get_current_user(&mut self, fallback_code: &str) -> TluResult<StudentUser> {
        // Prefer /thong-tin-sinh-vien.html which contains both full name and administrative class (Lớp học)
        if let Ok(profile_html) = self.get_html("/thong-tin-sinh-vien.html").await {
            let user = parse_profile_from_html(&profile_html, fallback_code);
            if !user.full_name.is_empty() {
                return Ok(user);
            }
        }
        let html = self.get_html("/lich-theo-tuan.html").await?;
        Ok(parse_profile_from_html(&html, fallback_code))
    }

    pub async fn get_semesters(&mut self) -> TluResult<Vec<Semester>> {
        let html = self.get_html("/lich-theo-tien-do.html").await?;
        let sems = parse_semesters_from_select(&html, "IDDot");
        Ok(sems)
    }

    pub async fn get_course_hours(&self) -> TluResult<Vec<CourseHour>> {
        Ok(CourseHour::default_tlu_hours())
    }

    pub async fn get_schedule_and_exams(
        &mut self,
        semester_id: i64,
        sem_start_ms: i64,
        student_code: &str,
    ) -> TluResult<(Vec<EnrolledCourse>, Vec<ExamRoom>)> {
        let id_str = semester_id.to_string();
        let html = self
            .post_form(
                "/SinhVien/GetDanhSachLichTheoTienDo",
                &[("pIdDot", id_str.as_str()), ("pLoaiLich", "0")],
                false,
            )
            .await?;
        let (mut courses, mut exams) =
            parse_schedule_and_exams_from_progress_html(&html, sem_start_ms, student_code);

        // If progress table has no entries yet, also check current weekly grid
        if courses.is_empty() && exams.is_empty() {
            let now_ms = vn_today_epoch_ms().to_string();
            if let Ok(wk_html) = self
                .post_form(
                    "/SinhVien/GetDanhSachLichTheoTuan",
                    &[("pNgayHienTai", now_ms.as_str()), ("pLoaiLich", "0")],
                    false,
                )
                .await
            {
                let (wk_c, wk_e) = parse_schedule_and_exams_from_weekly_html(&wk_html, student_code);
                courses = wk_c;
                exams = wk_e;
            }
        }

        Ok((courses, exams))
    }

    pub async fn get_exam_periods(&self, semester_id: i64) -> TluResult<Vec<ExamPeriod>> {
        Ok(vec![ExamPeriod {
            id: semester_id,
            exam_period_code: semester_id.to_string(),
            name: "Học kỳ chính".to_string(),
            start_date: 0,
            end_date: 0,
            number_of_exam_days: 0,
        }])
    }

    pub async fn get_tuition(&mut self) -> TluResult<TuitionSummary> {
        let json = self
            .post_form(
                "/SinhVien/GetDienBienCongNoKhoanThuHocPhi",
                &[
                    ("sort", ""),
                    ("page", "1"),
                    ("pageSize", "200"),
                    ("group", "DotText-asc"),
                    ("aggregate", ""),
                    ("filter", ""),
                    ("pIdDot", ""),
                    ("k", ""),
                ],
                false,
            )
            .await?;
        parse_tuition_from_kendo_json(&json)
    }

    pub async fn get_grades(&mut self) -> TluResult<(Vec<StudentMark>, String)> {
        let html = self.get_html("/ket-qua-hoc-tap.html").await?;
        Ok(parse_grades_from_html(&html))
    }

    pub async fn get_education_program(
        &mut self,
        grades: &[StudentMark],
        class_code: &str,
    ) -> TluResult<EducationProgramProgress> {
        let page_html = self
            .get_html("/chuong-trinh-khung-theo-khoi-kien-thuc.html")
            .await?;
        let id_str = parse_ctk_id_str(&page_html).ok_or_else(|| {
            TluError::Parse("Không tìm thấy mã chương trình khung (IDCTKStr).".to_string())
        })?;
        let detail_html = self
            .post_form(
                "/SinhVien/CTK_ChuongTrinhKhungTheoKhoiKienThucDetail",
                &[
                    ("pIDStr", id_str.as_str()),
                    ("pIsHocKy", "false"),
                    ("pIsPrint", "false"),
                ],
                false,
            )
            .await?;
        Ok(parse_ctk_blocks_from_html(&detail_html, grades, class_code))
    }

    pub async fn get_registration_periods(&mut self) -> TluResult<Vec<Semester>> {
        let html = self.get_html("/dang-ky-hoc-phan.html").await?;
        Ok(parse_semesters_from_select(&html, "cboIDDotDangKy"))
    }

    pub async fn get_registration_data(
        &mut self,
        period_id: i64,
    ) -> TluResult<RegistrationPeriodData> {
        let id_str = period_id.to_string();
        let subjects_html = self
            .post_form(
                "/SinhVienDangKy/MonHocPhanChoDangKy",
                &[
                    ("param[IDDotDangKy]", id_str.as_str()),
                    ("param[IDLoaiDangKy]", "1"),
                ],
                false,
            )
            .await?;
        let mut subjects = parse_registration_subjects_html(&subjects_html);

        let registered_html = self
            .post_form(
                "/SinhVienDangKy/HocPhanDaDangKy",
                &[
                    ("param[IDDotDangKy]", id_str.as_str()),
                    ("param[IDLoaiDangKy]", "1"),
                ],
                false,
            )
            .await
            .unwrap_or_default();
        if let Some(cls_name) = extract_student_class_from_html(&registered_html) {
            self.detected_class_name = cls_name;
        }
        let registered = parse_registered_classes_html(&registered_html, period_id);

        for reg_cls in registered {
            if let Some(grp) = subjects
                .iter_mut()
                .find(|s| s.subject_name.eq_ignore_ascii_case(&reg_cls.subject_name))
            {
                grp.classes.insert(0, reg_cls);
            } else {
                subjects.insert(
                    0,
                    SubjectRegistrationGroup {
                        subject_code: reg_cls.code.clone(),
                        subject_name: reg_cls.subject_name.clone(),
                        credits: reg_cls.credits,
                        ds_hoc_phan_duoc_hoc: String::new(),
                        ma_mon_cha: String::new(),
                        classes_loaded: true,
                        classes: vec![reg_cls],
                    },
                );
            }
        }

        Ok(RegistrationPeriodData {
            period_id,
            start_date: None,
            end_date: None,
            subjects,
        })
    }

    /// Lazily load open class sections + detailed weekly timetables for a single subject
    /// when the student expands that subject accordion on `sv.tlu.edu.vn`.
    pub async fn get_classes_for_subject(
        &mut self,
        period_id: i64,
        subject: &SubjectRegistrationGroup,
        sem_start_ms: i64,
    ) -> TluResult<Vec<RegistrationClass>> {
        self.get_classes_for_subject_fast(period_id, subject, sem_start_ms, "", None)
            .await
    }

    /// Load open class sections for a subject, prioritizing `student_class` for detail fetches.
    /// When `max_detail_fetches` is `Some(limit)` (background auto-load), always fetches full
    /// timetables for `student_class` sections plus up to `limit` total sections so 70-class
    /// general subjects never stall background pre-loading.
    pub async fn get_classes_for_subject_fast(
        &mut self,
        period_id: i64,
        subject: &SubjectRegistrationGroup,
        sem_start_ms: i64,
        student_class: &str,
        max_detail_fetches: Option<usize>,
    ) -> TluResult<Vec<RegistrationClass>> {
        let id_str = period_id.to_string();
        let html = self
            .post_form(
                "/SinhVienDangKy/LopHocPhanChoDangKy",
                &[
                    ("param[IDDotDangKy]", id_str.as_str()),
                    ("param[MaMonHoc]", subject.subject_code.as_str()),
                    ("param[DSHocPhanDuocHoc]", subject.ds_hoc_phan_duoc_hoc.as_str()),
                    ("param[IsLHPKhongTrungLich]", "false"),
                    ("param[LoaiDKHP]", "1"),
                    ("param[MaMonCha]", subject.ma_mon_cha.as_str()),
                ],
                false,
            )
            .await?;

        let mut classes = parse_open_classes_html(
            &html,
            period_id,
            &subject.subject_code,
            &subject.subject_name,
            subject.credits,
            &subject.ma_mon_cha,
        );

        if classes.is_empty() && html.len() > 500 {
            let preview: String = html
                .find("<tbody")
                .map(|p| &html[p..])
                .unwrap_or(&html)
                .chars()
                .take(260)
                .collect();
            crate::logger::log_warn(
                crate::logger::LogCategory::Reg,
                format!("{} trả về 0 lớp từ {}B HTML", subject.subject_code, html.len()),
                preview.replace('\r', " ").replace('\n', " "),
            );
        } else {
            crate::logger::log_info(
                crate::logger::LogCategory::Reg,
                format!("Đã tải {} lớp học phần cho {}", classes.len(), subject.subject_code),
                "",
            );
        }

        // Prioritize the student's own administrative class first before detail fetches
        if !student_class.is_empty() {
            classes.sort_by_key(|c| if is_default_class_for_student(c, student_class) { 0u8 } else { 1u8 });
        }

        // Fetch timetable & registration GUID for class sections sequentially
        let mut fetched_details = 0usize;
        for cls in &mut classes {
            let is_mine = !student_class.is_empty() && is_default_class_for_student(cls, student_class);
            if let Some(limit) = max_detail_fetches {
                if !is_mine && fetched_details >= limit {
                    continue;
                }
            }
            let guid = cls
                .raw_json
                .get("guid_lhp")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let ma_mon_cha = cls
                .raw_json
                .get("ma_mon_cha")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if guid.is_empty() {
                continue;
            }
            fetched_details += 1;
            if let Ok(detail_html) = self
                .post_form(
                    "/SinhVienDangKy/ChiTietLopHocPhanChoDangKy",
                    &[
                        ("param[GuidIDLopHocPhan]", guid.as_str()),
                        ("param[MaMonCha]", ma_mon_cha.as_str()),
                    ],
                    false,
                )
                .await
            {
                let (slots, guid_dk, nhom_th) =
                    parse_class_detail_slots_html(&detail_html, sem_start_ms);
                cls.timetables = slots;
                if let Some(g) = guid_dk {
                    cls.raw_json["guid_lhp"] = Value::String(g);
                }
                if let Some(n) = nhom_th {
                    cls.raw_json["nhom_th"] = Value::Number(n.into());
                }
            }
        }

        Ok(classes)
    }

    /// Strictly 1 single HTTP `POST /dang-ky-hoc-phan.html` attempt for sequential course hunting
    /// and direct 1-tap registration. Never sends duplicate concurrent requests.
    pub async fn register_course_single_attempt(
        &mut self,
        period_id: i64,
        class_raw_json: &Value,
    ) -> TluResult<RegistrationActionResult> {
        let id_dot = class_raw_json
            .get("id_dot")
            .and_then(Value::as_i64)
            .filter(|&x| x > 0)
            .unwrap_or(period_id)
            .to_string();
        let loai_dk = class_raw_json
            .get("id_loai_dk")
            .and_then(Value::as_i64)
            .unwrap_or(1)
            .to_string();
        let guid = class_raw_json
            .get("guid_lhp")
            .and_then(Value::as_str)
            .unwrap_or("");
        if guid.is_empty() {
            return Err(TluError::RegistrationFailed(
                "Thiếu mã định danh lớp học phần (GuidIDLopHocPhan). Hãy mở lại danh sách lớp để cập nhật."
                    .to_string(),
            ));
        }
        let ma_mon_cha = class_raw_json
            .get("ma_mon_cha")
            .and_then(Value::as_str)
            .unwrap_or("");
        let nhom_str = class_raw_json
            .get("nhom_th")
            .and_then(Value::as_i64)
            .map(|n| n.to_string())
            .unwrap_or_default();

        let mut params: Vec<(&str, &str)> = vec![
            ("param[IDDotDangKy]", id_dot.as_str()),
            ("param[IDLoaiDangKy]", loai_dk.as_str()),
            ("param[GuidIDLopHocPhan]", guid),
            ("param[MaMonCha]", ma_mon_cha),
        ];
        if !nhom_str.is_empty() {
            params.push(("param[IDNhomThucHanh]", nhom_str.as_str()));
        }

        let body = self.post_form("/dang-ky-hoc-phan.html", &params, true).await?;
        parse_asc_action_json(&body)
    }

    /// Cancel an already-registered course via `POST /SinhVienDangKy/HuyDangKyHocPhan`.
    pub async fn cancel_course(&mut self, class_raw_json: &Value) -> TluResult<RegistrationActionResult> {
        let id_dkhp = class_raw_json
            .get("id_dkhp")
            .and_then(Value::as_str)
            .unwrap_or("");
        let guid = class_raw_json
            .get("guid_dk_lhp")
            .or_else(|| class_raw_json.get("guid_lhp"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if id_dkhp.is_empty() || guid.is_empty() {
            return Err(TluError::RegistrationFailed(
                "Không tìm thấy mã hủy đăng ký cho lớp này. Hãy tải lại danh sách lớp đã đăng ký."
                    .to_string(),
            ));
        }

        let body = self
            .post_form(
                "/SinhVienDangKy/HuyDangKyHocPhan",
                &[
                    ("param[IDDangKyHocPhan]", id_dkhp),
                    ("param[GuidIDDangKyLopHocPhan]", guid),
                ],
                true,
            )
            .await?;
        parse_asc_action_json(&body)
    }
}

fn parse_cookie_header_string(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for part in raw.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_string(), v.trim().to_string());
            }
        }
    }
    map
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

/// Convert raw HTTP error bodies (HTML 404/502 pages or JSON error payloads) into concise Vietnamese messages.
pub fn summarize_error_body(status: u16, body: &str) -> String {
    if let Ok(val) = serde_json::from_str::<Value>(body) {
        for key in ["ExceptionMessage", "error_description", "Message", "message", "error"] {
            if let Some(s) = val.get(key).and_then(Value::as_str) {
                if !s.trim().is_empty() {
                    return s.trim().to_string();
                }
            }
        }
    }
    let trimmed = body.trim();
    let lower = trimmed.to_lowercase();
    let is_html = lower.starts_with("<!doctype")
        || lower.starts_with("<html")
        || (lower.contains("<html") && lower.contains("<body"));
    if is_html {
        return match status {
            404 => "Không tìm thấy địa chỉ yêu cầu trên cổng sv.tlu.edu.vn (HTTP 404).".to_string(),
            502 | 503 | 504 => {
                "Máy chủ sv.tlu.edu.vn đang quá tải hoặc bảo trì, vui lòng thử lại sau.".to_string()
            }
            _ => format!("Máy chủ sv.tlu.edu.vn trả về trang lỗi (HTTP {status})."),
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
