use std::time::Duration;

use chrono::{FixedOffset, TimeZone, Utc};
use dioxus::prelude::*;
use tlu_core::{
    academic_week_for_date, backoff_delay_ms, build_demo_dataset, client::flatten_semesters,
    is_retryable_error, pick_main_exam_period, pick_main_register_period, storage, today_vn,
    CourseHour, EducationProgramProgress, EnrolledCourse, ExamPeriod, ExamRoom, HostHealth,
    RegistrationPeriodData, SavedSession, Semester, StudentMark, StudentUser, TluClient, TluError,
    TuitionSummary, DEFAULT_TLU_BASE_URL,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    Schedule,
    Exams,
    Registration,
    Tuition,
    Grades,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleMode {
    Today,
    WeekGrid,
}

fn vn_time_now() -> String {
    let offset = FixedOffset::east_opt(7 * 3600).expect("UTC+7");
    Utc::now().with_timezone(&offset).format("%H:%M:%S").to_string()
}

fn format_cache_time(ms: i64) -> String {
    let offset = FixedOffset::east_opt(7 * 3600).expect("UTC+7");
    Utc.timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.with_timezone(&offset).format("%H:%M %d/%m").to_string())
        .unwrap_or_else(|| "vừa lưu".to_string())
}

/// Global reactive state shared across all iOS tabs via Dioxus context.
#[derive(Clone, Copy)]
pub struct AppState {
    pub is_authenticated: Signal<bool>,
    pub is_demo_mode: Signal<bool>,
    pub active_tab: Signal<AppTab>,
    pub schedule_mode: Signal<ScheduleMode>,

    pub client: Signal<TluClient>,
    pub user: Signal<Option<StudentUser>>,
    /// Kept strictly in memory (never saved to disk) for silent auto-reauth if TLU drops token mid-rush.
    pub session_credentials: Signal<Option<(String, String)>>,

    pub semesters: Signal<Vec<Semester>>,
    pub selected_semester_id: Signal<i64>,
    pub selected_week: Signal<u8>,
    pub course_hours: Signal<Vec<CourseHour>>,
    pub courses: Signal<Vec<EnrolledCourse>>,

    pub exam_periods: Signal<Vec<ExamPeriod>>,
    pub selected_exam_period_id: Signal<i64>,
    pub selected_exam_round: Signal<u8>,
    pub exam_rooms: Signal<Vec<ExamRoom>>,

    pub tuition: Signal<Option<TuitionSummary>>,
    pub grades: Signal<Vec<StudentMark>>,
    pub education_program: Signal<Option<EducationProgramProgress>>,

    pub selected_reg_period_id: Signal<i64>,
    pub registration: Signal<Option<RegistrationPeriodData>>,
    pub reg_cache_label: Signal<Option<String>>,
    pub reg_from_offline_cache: Signal<bool>,

    // Congestion-resilience & auto-retry queue state
    pub reg_queue: Signal<Vec<i64>>,
    pub reg_worker_running: Signal<bool>,
    pub reg_retry_interval_ms: Signal<u64>,
    pub reg_watch_full_slots: Signal<bool>,
    pub reg_logs: Signal<Vec<String>>,
    pub keep_alive_active: Signal<bool>,
    pub last_ping_ms: Signal<Option<u64>>,
    pub mirror_health: Signal<Vec<HostHealth>>,

    pub loading: Signal<bool>,
    pub dark_mode: Signal<bool>,
    pub error_banner: Signal<Option<String>>,
    pub toast_message: Signal<Option<String>>,
}

impl AppState {
    pub fn init() -> Self {
        let mut is_auth = false;
        let mut initial_client = TluClient::new(DEFAULT_TLU_BASE_URL);
        let mut initial_user = None;

        if let Ok(Some(saved)) = storage::load_session() {
            initial_client = TluClient::with_token(saved.base_url.clone(), saved.token);
            initial_user = Some(saved.user);
            is_auth = true;
        }

        let mut initial_reg = None;
        let mut initial_cache_label = None;
        if let Ok(Some(cached)) = storage::load_registration_cache(None) {
            initial_cache_label = Some(format_cache_time(cached.saved_at_ms));
            initial_reg = Some(cached.data);
        }

        Self {
            is_authenticated: use_signal(|| is_auth),
            is_demo_mode: use_signal(|| false),
            active_tab: use_signal(|| AppTab::Schedule),
            schedule_mode: use_signal(|| ScheduleMode::Today),
            client: use_signal(|| initial_client),
            user: use_signal(|| initial_user),
            session_credentials: use_signal(|| None),
            semesters: use_signal(Vec::new),
            selected_semester_id: use_signal(|| 0),
            selected_week: use_signal(|| 1),
            course_hours: use_signal(CourseHour::default_tlu_hours),
            courses: use_signal(Vec::new),
            exam_periods: use_signal(Vec::new),
            selected_exam_period_id: use_signal(|| 0),
            selected_exam_round: use_signal(|| 1),
            exam_rooms: use_signal(Vec::new),
            tuition: use_signal(|| None),
            grades: use_signal(Vec::new),
            education_program: use_signal(|| None),
            selected_reg_period_id: use_signal(|| 0),
            registration: use_signal(|| initial_reg),
            reg_cache_label: use_signal(|| initial_cache_label),
            reg_from_offline_cache: use_signal(|| false),
            reg_queue: use_signal(Vec::new),
            reg_worker_running: use_signal(|| false),
            reg_retry_interval_ms: use_signal(|| 2000),
            reg_watch_full_slots: use_signal(|| true),
            reg_logs: use_signal(Vec::new),
            keep_alive_active: use_signal(|| false),
            last_ping_ms: use_signal(|| None),
            mirror_health: use_signal(Vec::new),
            loading: use_signal(|| false),
            dark_mode: use_signal(|| true),
            error_banner: use_signal(|| None),
            toast_message: use_signal(|| None),
        }
    }

    pub fn push_reg_log(mut self, msg: impl Into<String>) {
        let entry = format!("[{}] {}", vn_time_now(), msg.into());
        let mut logs = self.reg_logs.write();
        logs.insert(0, entry);
        if logs.len() > 25 {
            logs.truncate(25);
        }
    }

    pub fn toggle_queue_class(mut self, class_id: i64) {
        let mut q = self.reg_queue.write();
        if let Some(pos) = q.iter().position(|&id| id == class_id) {
            q.remove(pos);
        } else {
            q.push(class_id);
        }
    }

    pub fn load_demo(mut self) {
        let demo = build_demo_dataset();
        let current_sem = demo.semesters.first().cloned();
        let sem_id = current_sem.as_ref().map(|s| s.id).unwrap_or(0);
        let week = current_sem
            .as_ref()
            .map(|s| academic_week_for_date(s, today_vn()))
            .unwrap_or(1);
        let reg_period_id = current_sem
            .as_ref()
            .and_then(|s| pick_main_register_period(&s.register_periods))
            .map(|p| p.id)
            .unwrap_or(demo.registration.period_id);
        let exam_period_id = pick_main_exam_period(&demo.exam_periods)
            .map(|p| p.id)
            .unwrap_or(0);

        self.is_demo_mode.set(true);
        self.is_authenticated.set(true);
        self.user.set(Some(demo.user));
        self.semesters.set(demo.semesters);
        self.selected_semester_id.set(sem_id);
        self.selected_week.set(week);
        self.course_hours.set(demo.course_hours);
        self.courses.set(demo.courses);
        self.exam_periods.set(demo.exam_periods);
        self.selected_exam_period_id.set(exam_period_id);
        self.selected_exam_round.set(1);
        self.exam_rooms.set(demo.exam_rooms);
        self.tuition.set(Some(demo.tuition));
        self.grades.set(demo.grades);
        self.education_program.set(Some(demo.education_program));
        self.selected_reg_period_id.set(reg_period_id);
        self.registration.set(Some(demo.registration));
        self.reg_cache_label.set(Some("Demo offline".to_string()));
        self.reg_from_offline_cache.set(false);
        self.reg_queue.set(Vec::new());
        self.reg_worker_running.set(false);
        self.reg_logs.set(Vec::new());
        self.error_banner.set(None);
        self.toast_message
            .set(Some("Đang chạy chế độ Demo (dữ liệu mẫu TLU)".to_string()));
    }

    pub fn logout(mut self) {
        let _ = storage::clear_session();
        self.reg_worker_running.set(false);
        self.keep_alive_active.set(false);
        self.is_authenticated.set(false);
        self.is_demo_mode.set(false);
        self.user.set(None);
        self.session_credentials.set(None);
        self.client.set(TluClient::default());
        self.semesters.set(Vec::new());
        self.courses.set(Vec::new());
        self.exam_periods.set(Vec::new());
        self.exam_rooms.set(Vec::new());
        self.tuition.set(None);
        self.grades.set(Vec::new());
        self.education_program.set(None);
        self.registration.set(None);
        self.reg_queue.set(Vec::new());
        self.reg_logs.set(Vec::new());
        self.error_banner.set(None);
        self.toast_message.set(None);
    }

    pub async fn login_and_load(
        mut self,
        base_url: String,
        username: String,
        password: String,
    ) {
        self.loading.set(true);
        self.error_banner.set(None);
        self.toast_message.set(None);

        let mut cli = TluClient::new(base_url.clone());
        match cli.login(&username, &password).await {
            Ok(token) => match cli.get_current_user().await {
                Ok(profile) => {
                    let resolved_url = cli.base_url().to_string();
                    let _ = storage::save_session(&SavedSession {
                        base_url: resolved_url,
                        token,
                        user: profile.clone(),
                    });
                    self.session_credentials
                        .set(Some((username.clone(), password.clone())));
                    self.client.set(cli);
                    self.user.set(Some(profile));
                    self.is_demo_mode.set(false);
                    self.is_authenticated.set(true);
                    self.refresh_all().await;
                }
                Err(e) => {
                    self.error_banner.set(Some(e.to_string()));
                }
            },
            Err(e) => {
                self.error_banner.set(Some(e.to_string()));
            }
        }
        self.loading.set(false);
    }

    /// Try silently renewing the OAuth token in memory if TLU expired the session during congestion.
    pub async fn try_silent_reauth(mut self) -> bool {
        let Some((u, p)) = self.session_credentials.read().clone() else {
            return false;
        };
        let mut cli = self.client.read().clone();
        if let Ok(token) = cli.login(&u, &p).await {
            if let Some(user) = self.user.read().clone() {
                let _ = storage::save_session(&SavedSession {
                    base_url: cli.base_url().to_string(),
                    token,
                    user,
                });
            }
            self.client.set(cli);
            self.push_reg_log("↻ Tự động gia hạn token thành công");
            return true;
        }
        false
    }

    pub async fn refresh_all(mut self) {
        if *self.is_demo_mode.read() {
            self.load_demo();
            return;
        }
        self.loading.set(true);
        self.error_banner.set(None);

        let cli = self.client.read().clone();

        // 1. Semesters & Course hours (auto-select current semester)
        let current_sem = cli.get_current_semester().await.ok();
        let years = cli.get_school_years().await.unwrap_or_default();
        let mut sems = flatten_semesters(&years);
        if let Some(ref cur) = current_sem {
            if !sems.iter().any(|s| s.id == cur.id) {
                sems.insert(0, cur.clone());
            }
        }

        let target_sem = current_sem
            .clone()
            .or_else(|| sems.iter().find(|s| s.is_current).cloned())
            .or_else(|| sems.first().cloned());

        self.semesters.set(sems);

        if let Ok(hours) = cli.get_course_hours().await {
            self.course_hours.set(hours);
        }

        if let Some(sem) = target_sem {
            let sem_id = sem.id;
            self.selected_semester_id.set(sem_id);
            self.selected_week
                .set(academic_week_for_date(&sem, today_vn()));

            match cli.get_schedule(sem_id).await {
                Ok(list) => self.courses.set(list),
                Err(e) => self.error_banner.set(Some(e.to_string())),
            }

            // Exams: auto semester, default exam period = "Học kỳ chính"
            self.load_exams_for_semester(sem_id).await;

            // Registration: default to main semester period
            if let Some(period) = pick_main_register_period(&sem.register_periods) {
                self.selected_reg_period_id.set(period.id);
                self.load_registration_for_period(period.id).await;
            }
        }

        if let Ok(t) = cli.get_tuition().await {
            self.tuition.set(Some(t));
        }

        let loaded_grades = match cli.get_grades().await {
            Ok(g) => {
                self.grades.set(g.clone());
                g
            }
            Err(_) => Vec::new(),
        };

        if let Ok(prog) = cli.get_education_program(&loaded_grades).await {
            self.education_program.set(Some(prog));
        }

        self.loading.set(false);
    }

    pub async fn switch_semester(mut self, semester_id: i64) {
        self.selected_semester_id.set(semester_id);
        if let Some(sem) = self
            .semesters
            .read()
            .iter()
            .find(|s| s.id == semester_id)
            .cloned()
        {
            self.selected_week
                .set(academic_week_for_date(&sem, today_vn()));
        }

        if *self.is_demo_mode.read() {
            return;
        }

        self.loading.set(true);
        let cli = self.client.read().clone();
        match cli.get_schedule(semester_id).await {
            Ok(list) => self.courses.set(list),
            Err(e) => self.error_banner.set(Some(e.to_string())),
        }
        self.load_exams_for_semester(semester_id).await;
        self.loading.set(false);
    }

    pub async fn load_exams_for_semester(mut self, semester_id: i64) {
        if *self.is_demo_mode.read() {
            return;
        }
        let cli = self.client.read().clone();
        match cli.get_exam_periods(semester_id).await {
            Ok(periods) => {
                // Default to "Học kỳ chính" instead of English/supplementary periods
                let picked_id = pick_main_exam_period(&periods).map(|p| p.id).unwrap_or(0);
                self.exam_periods.set(periods);
                self.selected_exam_period_id.set(picked_id);
                if picked_id != 0 {
                    let round = *self.selected_exam_round.read();
                    if let Ok(rooms) = cli.get_exam_rooms(semester_id, picked_id, round).await {
                        self.exam_rooms.set(rooms);
                    }
                } else {
                    self.exam_rooms.set(Vec::new());
                }
            }
            Err(_) => {
                self.exam_periods.set(Vec::new());
                self.exam_rooms.set(Vec::new());
            }
        }
    }

    pub async fn load_exam_rooms(mut self, period_id: i64, round: u8) {
        self.selected_exam_period_id.set(period_id);
        self.selected_exam_round.set(round);
        if *self.is_demo_mode.read() {
            return;
        }
        let sem_id = *self.selected_semester_id.read();
        let cli = self.client.read().clone();
        self.loading.set(true);
        match cli.get_exam_rooms(sem_id, period_id, round).await {
            Ok(rooms) => self.exam_rooms.set(rooms),
            Err(e) => self.error_banner.set(Some(e.to_string())),
        }
        self.loading.set(false);
    }

    pub async fn load_registration_for_period(mut self, period_id: i64) {
        self.selected_reg_period_id.set(period_id);
        if *self.is_demo_mode.read() {
            return;
        }
        let Some(person_id) = self.user.read().as_ref().map(|u| u.person_id) else {
            return;
        };
        self.loading.set(true);
        let cli = self.client.read().clone();
        match cli.get_registration_data(person_id, period_id).await {
            Ok(data) => {
                if let Ok(cached) = storage::save_registration_cache(&data) {
                    self.reg_cache_label
                        .set(Some(format_cache_time(cached.saved_at_ms)));
                }
                self.reg_from_offline_cache.set(false);
                self.registration.set(Some(data));
            }
            Err(e) => {
                // Fallback to offline cache if server is congested during rush hour!
                if let Ok(Some(cached)) = storage::load_registration_cache(Some(period_id))
                    .or_else(|_| storage::load_registration_cache(None))
                {
                    let label = format_cache_time(cached.saved_at_ms);
                    self.reg_cache_label.set(Some(label.clone()));
                    self.reg_from_offline_cache.set(true);
                    self.registration.set(Some(cached.data));
                    self.push_reg_log(format!(
                        "⚠ Máy chủ nghẽn → dùng cache offline ({label}) để giữ danh sách lớp"
                    ));
                } else {
                    self.registration.set(None);
                    self.error_banner.set(Some(e.to_string()));
                }
            }
        }
        self.loading.set(false);
    }

    pub async fn check_mirrors_and_pick_fastest(mut self) {
        if *self.is_demo_mode.read() {
            self.mirror_health.set(vec![
                HostHealth {
                    host: "https://sinhvien1.tlu.edu.vn".to_string(),
                    reachable: true,
                    latency_ms: Some(92),
                    detail: "Ổn định (92ms)".to_string(),
                },
                HostHealth {
                    host: "https://svbackup.tlu.edu.vn".to_string(),
                    reachable: true,
                    latency_ms: Some(148),
                    detail: "Ổn định (148ms)".to_string(),
                },
            ]);
            self.last_ping_ms.set(Some(92));
            return;
        }

        self.push_reg_log("Đang đo độ trễ các máy chủ TLU...");
        let cli = self.client.read().clone();
        let results = cli.ping_mirrors().await;
        if let Some(fastest) = results
            .iter()
            .filter(|h| h.reachable)
            .min_by_key(|h| h.latency_ms.unwrap_or(u64::MAX))
        {
            self.client.write().set_base_url(fastest.host.clone());
            self.last_ping_ms.set(fastest.latency_ms);
            self.push_reg_log(format!(
                "✓ Đã chọn máy chủ nhanh nhất: {} ({})",
                fastest.host.replace("https://", ""),
                fastest.detail
            ));
        } else {
            self.push_reg_log("⚠ Tất cả máy chủ đang phản hồi chậm / nghẽn");
        }
        self.mirror_health.set(results);
    }

    pub async fn run_keep_alive_loop(mut self) {
        if *self.keep_alive_active.read() {
            self.keep_alive_active.set(false);
            self.push_reg_log("Đã tắt chế độ Giữ kết nối (Pre-warm)");
            return;
        }
        self.keep_alive_active.set(true);
        self.push_reg_log("✓ Bật Giữ kết nối (ping mỗi 45s giữ ấm TLS & token)");

        while *self.keep_alive_active.read() {
            if *self.is_demo_mode.read() {
                self.last_ping_ms.set(Some(88));
            } else {
                let cli = self.client.read().clone();
                match cli.keep_alive().await {
                    Ok(ms) => {
                        self.last_ping_ms.set(Some(ms));
                        self.push_reg_log(format!("✓ Kết nối ấm ({ms}ms)"));
                    }
                    Err(TluError::SessionExpired) => {
                        self.push_reg_log("⚠ Phiên hết hạn, đang tự gia hạn...");
                        let _ = self.try_silent_reauth().await;
                    }
                    Err(_) => {
                        self.last_ping_ms.set(None);
                        self.push_reg_log("⚠ Ping chậm / nghẽn mạng — sẽ thử lại sau 45s");
                    }
                }
            }

            // Sleep in small ticks so Stop responds immediately
            for _ in 0..45 {
                if !*self.keep_alive_active.read() {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }

    /// Congestion-resilient auto-retry queue worker:
    /// Submits queued courses politely with jitter, automatic mirror failover,
    /// silent token renewal on 401, and optional full-slot watching.
    pub async fn start_or_stop_queue_worker(mut self) {
        if *self.reg_worker_running.read() {
            self.reg_worker_running.set(false);
            self.push_reg_log("⏹ Đã dừng hàng đợi đăng ký theo yêu cầu");
            return;
        }

        if self.reg_queue.read().is_empty() {
            self.toast_message
                .set(Some("Hãy bấm \"+ Hàng đợi\" ở các lớp muốn đăng ký trước.".to_string()));
            return;
        }

        self.reg_worker_running.set(true);
        self.push_reg_log("▶ Bắt đầu gửi hàng đợi (Chế độ Chống nghẽn)");

        let mut round_no: u32 = 0;

        while *self.reg_worker_running.read() {
            let queue_snapshot = self.reg_queue.read().clone();
            if queue_snapshot.is_empty() {
                self.push_reg_log("✓ Đã hoàn tất toàn bộ hàng đợi đăng ký!");
                self.toast_message
                    .set(Some("Đã đăng ký xong toàn bộ các lớp trong hàng đợi!".to_string()));
                break;
            }

            round_no += 1;
            let period_id = *self.selected_reg_period_id.read();
            let watch_full = *self.reg_watch_full_slots.read();

            // Demo mode simulation
            if *self.is_demo_mode.read() {
                let first_id = queue_snapshot[0];
                self.toggle_register_class(first_id, false).await;
                self.reg_queue.write().retain(|&id| id != first_id);
                self.push_reg_log(format!("✓ Vòng #{round_no}: Đăng ký thành công lớp #{first_id} (Demo)"));
                tokio::time::sleep(Duration::from_millis(600)).await;
                continue;
            }

            let Some(person_id) = self.user.read().as_ref().map(|u| u.person_id) else {
                self.push_reg_log("✕ Chưa có thông tin sinh viên.");
                break;
            };

            // If watching full slots, refresh registration data periodically to detect open slots
            if watch_full && round_no > 1 {
                let cli = self.client.read().clone();
                if let Ok(fresh) = cli.get_registration_data(person_id, period_id).await {
                    let _ = storage::save_registration_cache(&fresh);
                    self.reg_from_offline_cache.set(false);
                    self.registration.set(Some(fresh));
                }
            }

            let mut had_retryable = false;

            for class_id in queue_snapshot {
                if !*self.reg_worker_running.read() {
                    break;
                }

                let target_cls = self.registration.read().as_ref().and_then(|d| {
                    d.subjects
                        .iter()
                        .flat_map(|s| s.classes.iter())
                        .find(|c| c.id == class_id)
                        .cloned()
                });

                let Some(cls) = target_cls else {
                    self.reg_queue.write().retain(|&id| id != class_id);
                    continue;
                };

                if cls.is_selected {
                    self.reg_queue.write().retain(|&id| id != class_id);
                    self.push_reg_log(format!("✓ {} đã có trong danh sách đã đăng ký", cls.code));
                    continue;
                }

                if cls.is_full && watch_full {
                    self.push_reg_log(format!(
                        "⏳ Vòng #{round_no}: {} đang đầy ({}/{}), tiếp tục canh slot...",
                        cls.code, cls.number_student, cls.max_student
                    ));
                    had_retryable = true;
                    continue;
                }

                let cli = self.client.read().clone();
                match cli
                    .register_course_fast(person_id, period_id, &cls.raw_json)
                    .await
                {
                    Ok(res) => {
                        self.reg_queue.write().retain(|&id| id != class_id);
                        self.push_reg_log(format!("✓ {} THÀNH CÔNG: {}", cls.code, res.message));
                        // Mark selected locally immediately
                        if let Some(ref mut data) = *self.registration.write() {
                            for s in &mut data.subjects {
                                for c in &mut s.classes {
                                    if c.id == class_id {
                                        c.is_selected = true;
                                        c.number_student += 1;
                                    }
                                }
                            }
                        }
                    }
                    Err(TluError::SessionExpired) => {
                        self.push_reg_log("⚠ 401 hết phiên — đang tự đăng nhập lại...");
                        if self.try_silent_reauth().await {
                            had_retryable = true;
                        } else {
                            self.push_reg_log("✕ Không thể tự gia hạn phiên. Vui lòng đăng nhập lại.");
                            self.reg_worker_running.set(false);
                            break;
                        }
                    }
                    Err(e) => {
                        if is_retryable_error(&e) || watch_full {
                            had_retryable = true;
                            self.push_reg_log(format!(
                                "↻ Vòng #{round_no} ({}): {} — sẽ thử lại",
                                cls.code, e
                            ));
                        } else {
                            // Permanent business error (e.g. conflict/prereq) -> remove from queue
                            self.reg_queue.write().retain(|&id| id != class_id);
                            self.push_reg_log(format!("✕ {} không thể đăng ký: {}", cls.code, e));
                        }
                    }
                }
            }

            if !*self.reg_worker_running.read() || self.reg_queue.read().is_empty() {
                continue;
            }

            if !had_retryable {
                break;
            }

            let base_ms = *self.reg_retry_interval_ms.read();
            let sleep_ms = backoff_delay_ms(base_ms, 0);
            let ticks = (sleep_ms / 250).max(1);
            for _ in 0..ticks {
                if !*self.reg_worker_running.read() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }

        self.reg_worker_running.set(false);
    }

    pub async fn toggle_register_class(mut self, class_id: i64, currently_selected: bool) {
        let period_id = *self.selected_reg_period_id.read();

        if *self.is_demo_mode.read() {
            let mut reg = self.registration.write();
            if let Some(ref mut data) = *reg {
                for subj in &mut data.subjects {
                    for cls in &mut subj.classes {
                        if cls.id == class_id {
                            cls.is_selected = !currently_selected;
                            if cls.is_selected {
                                cls.number_student += 1;
                            } else {
                                cls.number_student = (cls.number_student - 1).max(0);
                            }
                        }
                    }
                }
            }
            self.toast_message.set(Some(if currently_selected {
                "Đã hủy đăng ký lớp (Demo)".to_string()
            } else {
                "Đăng ký lớp thành công (Demo)".to_string()
            }));
            return;
        }

        let Some(person_id) = self.user.read().as_ref().map(|u| u.person_id) else {
            return;
        };

        let raw_json = self.registration.read().as_ref().and_then(|d| {
            d.subjects
                .iter()
                .flat_map(|s| s.classes.iter())
                .find(|c| c.id == class_id)
                .map(|c| c.raw_json.clone())
        });

        let Some(payload) = raw_json else {
            return;
        };

        self.loading.set(true);
        self.error_banner.set(None);
        let cli = self.client.read().clone();
        let res = if currently_selected {
            cli.cancel_course(person_id, period_id, &payload).await
        } else {
            cli.register_course_fast(person_id, period_id, &payload).await
        };

        match res {
            Ok(action) => {
                self.toast_message.set(Some(action.message));
                self.load_registration_for_period(period_id).await;
            }
            Err(TluError::SessionExpired) => {
                if self.try_silent_reauth().await {
                    let retry_cli = self.client.read().clone();
                    let retry = if currently_selected {
                        retry_cli.cancel_course(person_id, period_id, &payload).await
                    } else {
                        retry_cli
                            .register_course_fast(person_id, period_id, &payload)
                            .await
                    };
                    match retry {
                        Ok(action) => {
                            self.toast_message.set(Some(action.message));
                            self.load_registration_for_period(period_id).await;
                        }
                        Err(e) => self.error_banner.set(Some(e.to_string())),
                    }
                } else {
                    self.error_banner
                        .set(Some(TluError::SessionExpired.to_string()));
                }
            }
            Err(e) => {
                self.error_banner.set(Some(e.to_string()));
            }
        }
        self.loading.set(false);
    }
}
