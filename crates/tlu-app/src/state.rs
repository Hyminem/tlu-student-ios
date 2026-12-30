use std::time::Duration;

use chrono::{FixedOffset, TimeZone, Utc};
use dioxus::prelude::*;
use tlu_core::{
    academic_week_for_date, backoff_delay_ms, build_upcoming_reminders, clear_saved_accounts,
    client::flatten_semesters, is_retryable_error, load_pinned_courses_for, load_saved_accounts,
    pick_main_exam_period, pick_main_register_period, remove_saved_account,
    request_ios_notification_permission, save_pinned_courses_for, storage, sync_ios_notifications,
    today_vn, upsert_saved_account, CourseHour, EducationProgramProgress, EnrolledCourse,
    ExamPeriod, ExamRoom, PinnedCourse, RegistrationClass, RegistrationPeriodData,
    SavedAccountCredentials, SavedSession, ScheduledReminder, Semester, StudentMark, StudentUser,
    TluClient, TluError, TuitionSummary, DEFAULT_TLU_BASE_URL,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReauthOutcome {
    Succeeded,
    RetryableError(String),
    PermanentFailure(String),
}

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
    Utc::now()
        .with_timezone(&offset)
        .format("%H:%M:%S")
        .to_string()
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
    pub active_tab: Signal<AppTab>,
    pub schedule_mode: Signal<ScheduleMode>,

    pub client: Signal<TluClient>,
    pub user: Signal<Option<StudentUser>>,
    /// Kept in RAM for silent auto-reauth if TLU drops/resets token mid-rush.
    pub session_credentials: Signal<Option<(String, String)>>,
    /// Multi-account saved list stored locally for 1-tap switching & auto token renewal.
    pub saved_accounts: Signal<Vec<SavedAccountCredentials>>,
    pub show_accounts_panel: Signal<bool>,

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

    // Zero-config pinned list & sequential retry-only-on-error course hunter
    pub pinned_courses: Signal<Vec<PinnedCourse>>,
    pub hunt_running: Signal<bool>,
    pub hunt_status: Signal<Option<String>>,
    pub hunt_logs: Signal<Vec<String>>,

    // Zero-waste rush-hour mode & lazy per-tab loading (avoids flooding school server on startup)
    pub rush_mode: Signal<bool>,
    pub schedule_loaded: Signal<bool>,
    pub exams_loaded: Signal<bool>,
    pub tuition_loaded: Signal<bool>,
    pub grades_loaded: Signal<bool>,
    pub reg_loaded: Signal<bool>,
    /// Prevents duplicate concurrent requests for the same tab or concurrent token renewals.
    pub tab_load_in_flight: Signal<Option<AppTab>>,
    pub reauth_in_flight: Signal<bool>,

    // iOS Local Notifications (3 days before exam, 30 min before class)
    pub notifications_enabled: Signal<bool>,
    pub scheduled_reminders: Signal<Vec<ScheduledReminder>>,
    pub show_notifications_panel: Signal<bool>,
    pub show_legal_sheet: Signal<bool>,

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

        let initial_saved_accounts = load_saved_accounts();
        let active_code = initial_user.as_ref().map(|u| u.student_code.as_str());
        let initial_creds = active_code.and_then(|code| {
            initial_saved_accounts
                .iter()
                .find(|a| a.student_code.eq_ignore_ascii_case(code))
                .map(|a| (a.student_code.clone(), a.password.clone()))
        });

        let mut initial_reg = None;
        let mut initial_cache_label = None;
        let mut initial_reg_period_id = 0;
        if let Ok(Some(cached)) = storage::load_registration_cache(None) {
            initial_cache_label = Some(format_cache_time(cached.saved_at_ms));
            initial_reg_period_id = cached.period_id;
            initial_reg = Some(cached.data);
        }

        let initial_pinned = load_pinned_courses_for(active_code);
        if let Some(first_pin) = initial_pinned.first() {
            if first_pin.period_id != 0 {
                initial_reg_period_id = first_pin.period_id;
            }
        }
        let has_pinned = !initial_pinned.is_empty();
        let initial_tab = if has_pinned {
            AppTab::Registration
        } else {
            AppTab::Schedule
        };
        let initial_from_cache = has_pinned && initial_reg.is_some();

        Self {
            is_authenticated: use_signal(|| is_auth),
            active_tab: use_signal(|| initial_tab),
            schedule_mode: use_signal(|| ScheduleMode::Today),
            client: use_signal(|| initial_client),
            user: use_signal(|| initial_user),
            session_credentials: use_signal(|| initial_creds),
            saved_accounts: use_signal(|| initial_saved_accounts),
            show_accounts_panel: use_signal(|| false),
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
            selected_reg_period_id: use_signal(|| initial_reg_period_id),
            registration: use_signal(|| initial_reg),
            reg_cache_label: use_signal(|| initial_cache_label),
            reg_from_offline_cache: use_signal(|| initial_from_cache),
            pinned_courses: use_signal(|| initial_pinned),
            hunt_running: use_signal(|| false),
            hunt_status: use_signal(|| None),
            hunt_logs: use_signal(Vec::new),
            rush_mode: use_signal(|| has_pinned),
            schedule_loaded: use_signal(|| false),
            exams_loaded: use_signal(|| false),
            tuition_loaded: use_signal(|| false),
            grades_loaded: use_signal(|| false),
            reg_loaded: use_signal(|| false),
            tab_load_in_flight: use_signal(|| None),
            reauth_in_flight: use_signal(|| false),
            notifications_enabled: use_signal(|| true),
            scheduled_reminders: use_signal(Vec::new),
            show_notifications_panel: use_signal(|| false),
            show_legal_sheet: use_signal(|| false),
            loading: use_signal(|| false),
            dark_mode: use_signal(|| true),
            error_banner: use_signal(|| None),
            toast_message: use_signal(|| None),
        }
    }

    #[cfg(test)]
    pub fn load_test_fixture(mut self) {
        let demo = tlu_core::build_demo_dataset();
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
        self.sync_notifications();
    }

    pub fn push_hunt_log(mut self, msg: impl Into<String>) {
        let text = msg.into();
        if text.starts_with("Lỗi ") || text.starts_with("Bỏ qua ") || text.contains("Không thể") {
            tlu_core::log_warn(tlu_core::LogCategory::Reg, &text, "");
        } else {
            tlu_core::log_info(tlu_core::LogCategory::Reg, &text, "");
        }
        let entry = format!("[{}] {}", vn_time_now(), text);
        let mut logs = self.hunt_logs.write();
        logs.insert(0, entry);
        if logs.len() > 20 {
            logs.truncate(20);
        }
    }

    /// Pin or unpin a class for course registration, persisted per student account
    /// so switching accounts keeps each student's own pinned courses separate.
    pub fn toggle_pin_class(mut self, period_id: i64, class: RegistrationClass) {
        let code = self.user.read().as_ref().map(|u| u.student_code.clone());
        let mut list = self.pinned_courses.write();
        if let Some(pos) = list.iter().position(|p| p.class.id == class.id) {
            list.remove(pos);
        } else {
            list.push(PinnedCourse { period_id, class });
        }
        let _ = save_pinned_courses_for(code.as_deref(), &list);
    }

    pub fn unpin_class_by_id(mut self, class_id: i64) {
        let code = self.user.read().as_ref().map(|u| u.student_code.clone());
        let mut list = self.pinned_courses.write();
        list.retain(|p| p.class.id != class_id);
        let _ = save_pinned_courses_for(code.as_deref(), &list);
    }

    /// Recompute and sync native iOS local notifications (3 days before exam, 30 min before class).
    pub fn sync_notifications(mut self) {
        if !*self.notifications_enabled.read() {
            sync_ios_notifications(&[]);
            self.scheduled_reminders.set(Vec::new());
            return;
        }

        request_ios_notification_permission();
        let sem_id = *self.selected_semester_id.read();
        let semesters = self.semesters.read().clone();
        let current_sem = semesters
            .iter()
            .find(|s| s.id == sem_id)
            .or_else(|| semesters.first());
        let courses = self.courses.read().clone();
        let hours = self.course_hours.read().clone();
        let exams = self.exam_rooms.read().clone();

        let reminders =
            build_upcoming_reminders(Utc::now(), current_sem, &courses, &hours, &exams);
        let scheduled = sync_ios_notifications(&reminders);
        tlu_core::log_info(
            tlu_core::LogCategory::Notif,
            format!("Đồng bộ thông báo: {} mục ({scheduled} lịch hẹn iOS)", reminders.len()),
            "",
        );
        self.scheduled_reminders.set(reminders);
    }

    pub fn toggle_notifications(mut self) {
        let next = !*self.notifications_enabled.read();
        self.notifications_enabled.set(next);
        self.sync_notifications();
        if next {
            let cnt = self.scheduled_reminders.read().len();
            self.toast_message.set(Some(format!(
                "Đã bật thông báo ({cnt} lời nhắc: lịch thi -3 ngày, lịch học -30 phút)"
            )));
        } else {
            self.toast_message
                .set(Some("Đã tắt thông báo lịch học & lịch thi".to_string()));
        }
    }

    /// Remove a single saved account from the local multi-account list without deleting other saved accounts.
    pub fn remove_saved_account_entry(mut self, student_code: String, base_url: String) {
        if let Ok(updated) = remove_saved_account(&student_code, &base_url) {
            self.saved_accounts.set(updated);
        }
        let cur_creds = self.session_credentials.read().clone();
        if let Some((cur_code, _)) = cur_creds {
            if cur_code.eq_ignore_ascii_case(&student_code) {
                self.session_credentials.set(None);
            }
        }
        tlu_core::log_info(
            tlu_core::LogCategory::Auth,
            format!("Đã xóa tài khoản {student_code} khỏi danh sách lưu"),
            "",
        );
    }

    pub fn delete_all_data_and_logout(mut self) {
        clear_saved_accounts();
        self.saved_accounts.set(Vec::new());
        tlu_core::clear_logs();
        let _ = storage::clear_all_local_data();
        sync_ios_notifications(&[]);
        self.pinned_courses.set(Vec::new());
        self.reg_cache_label.set(None);
        self.reg_from_offline_cache.set(false);
        self.scheduled_reminders.set(Vec::new());
        self.show_notifications_panel.set(false);
        self.show_accounts_panel.set(false);
        self.show_legal_sheet.set(false);
        self.logout();
    }

    fn clear_active_user_memory(&mut self) {
        self.hunt_running.set(false);
        self.semesters.set(Vec::new());
        self.courses.set(Vec::new());
        self.exam_periods.set(Vec::new());
        self.exam_rooms.set(Vec::new());
        self.tuition.set(None);
        self.grades.set(Vec::new());
        self.education_program.set(None);
        self.hunt_status.set(None);
        self.hunt_logs.set(Vec::new());
        self.schedule_loaded.set(false);
        self.exams_loaded.set(false);
        self.tuition_loaded.set(false);
        self.grades_loaded.set(false);
        self.reg_loaded.set(false);
        self.tab_load_in_flight.set(None);
        self.reauth_in_flight.set(false);
    }

    /// Log out of the current session while keeping ALL saved accounts intact for 1-tap switching.
    pub fn logout(mut self) {
        let _ = storage::clear_session();
        self.clear_active_user_memory();
        self.is_authenticated.set(false);
        self.user.set(None);
        self.session_credentials.set(None);
        self.client.set(TluClient::default());
        self.show_notifications_panel.set(false);
        self.show_accounts_panel.set(false);
        self.error_banner.set(None);
        self.toast_message.set(None);
    }

    /// 1-tap switch directly into another saved account from either LoginView or the Header switcher.
    pub async fn switch_to_saved_account(
        mut self,
        acc: SavedAccountCredentials,
        direct_to_registration: bool,
    ) {
        self.show_accounts_panel.set(false);
        self.clear_active_user_memory();
        self.login_and_load(
            acc.base_url,
            acc.student_code,
            acc.password,
            direct_to_registration,
        )
        .await;
    }

    pub async fn login_and_load(
        mut self,
        base_url: String,
        username: String,
        password: String,
        direct_to_registration: bool,
    ) {
        self.loading.set(true);
        self.error_banner.set(None);
        self.toast_message.set(None);

        let mut cli = TluClient::new(base_url.clone());
        match cli.login(&username, &password).await {
            Ok(token) => {
                // In direct-to-registration rush mode, reuse cached person_id for this student code
                // so we avoid even an extra `getCurrentUser` call while the portal is congested.
                let profile_res = if direct_to_registration {
                    if let Some(cached_user) = storage::load_last_profile(&username) {
                        tlu_core::log_info(
                            tlu_core::LogCategory::Auth,
                            "Dùng thông tin đã lưu (bỏ qua getCurrentUser để vào săn môn ngay)",
                            format!("person_id={}", cached_user.person_id),
                        );
                        Ok(cached_user)
                    } else {
                        cli.get_current_user().await
                    }
                } else {
                    cli.get_current_user().await
                };

                match profile_res {
                    Ok(mut profile) => {
                        // On normal (non-rush) login, fetch student's class_code if not already in getCurrentUser
                        if !direct_to_registration && profile.class_name.is_empty() {
                            if let Ok(info) = cli.get_program_info().await {
                                if !info.class_code.is_empty() {
                                    profile.class_name = info.class_code;
                                }
                            }
                        }

                        // Preserve previously known class_name from saved accounts if missing
                        if profile.class_name.is_empty() {
                            if let Some(prev) = load_saved_accounts()
                                .into_iter()
                                .find(|a| a.student_code.eq_ignore_ascii_case(username.trim()))
                            {
                                if !prev.class_name.is_empty() {
                                    profile.class_name = prev.class_name;
                                }
                            }
                        }

                        let resolved_url = cli.base_url().to_string();
                        let _ = storage::save_last_profile(&profile);
                        let _ = storage::save_session(&SavedSession {
                            base_url: resolved_url.clone(),
                            token,
                            user: profile.clone(),
                        });
                        let active_code = if !profile.student_code.is_empty() {
                            profile.student_code.clone()
                        } else {
                            username.trim().to_string()
                        };
                        self.session_credentials
                            .set(Some((active_code.clone(), password.clone())));

                        // Upsert into multi-account saved list WITHOUT overwriting other saved accounts
                        let creds = SavedAccountCredentials {
                            person_id: profile.person_id,
                            student_code: active_code.clone(),
                            student_name: profile.full_name.clone(),
                            class_name: profile.class_name.clone(),
                            password: password.clone(),
                            base_url: resolved_url,
                        };
                        if let Ok(updated_list) = upsert_saved_account(creds.clone()) {
                            tlu_core::log_info(
                                tlu_core::LogCategory::Auth,
                                format!(
                                    "Đã lưu tài khoản ({} • {} • {}) — tổng {} tài khoản",
                                    creds.student_name,
                                    if creds.class_name.is_empty() {
                                        "-"
                                    } else {
                                        &creds.class_name
                                    },
                                    creds.student_code,
                                    updated_list.len()
                                ),
                                "",
                            );
                            self.saved_accounts.set(updated_list);
                        }

                        // Load this specific student's own pinned courses & clear stale previous-user data
                        self.clear_active_user_memory();
                        let student_pinned = load_pinned_courses_for(Some(&active_code));
                        if let Some(first_pin) = student_pinned.first() {
                            if first_pin.period_id != 0 {
                                self.selected_reg_period_id.set(first_pin.period_id);
                            }
                        }
                        let has_pinned = !student_pinned.is_empty();
                        self.pinned_courses.set(student_pinned);

                        self.client.set(cli);
                        self.user.set(Some(profile));
                        self.is_authenticated.set(true);

                        if direct_to_registration {
                            self.rush_mode.set(true);
                            self.active_tab.set(AppTab::Registration);
                            tlu_core::log_info(
                                tlu_core::LogCategory::Reg,
                                "Vào thẳng chế độ săn môn (0 API nền)",
                                "",
                            );
                            self.toast_message.set(Some(
                                "Đã đăng nhập chế độ săn môn — chỉ gửi API đăng ký khi bạn bấm Săn môn."
                                    .to_string(),
                            ));
                        } else if has_pinned {
                            self.rush_mode.set(true);
                            self.active_tab.set(AppTab::Registration);
                        } else {
                            self.rush_mode.set(false);
                            self.active_tab.set(AppTab::Schedule);
                            self.ensure_tab_loaded(AppTab::Schedule).await;
                        }
                    }
                    Err(e) => {
                        self.error_banner.set(Some(e.to_string()));
                    }
                }
            }
            Err(e) => {
                self.error_banner.set(Some(e.to_string()));
            }
        }
        self.loading.set(false);
    }

    /// Silently renew OAuth token for the CURRENTLY active student account if TLU resets sessions (401).
    /// Deduplicates concurrent reauth attempts and distinguishes transient congestion errors
    /// (502/504/timeout -> keep hunting & retry!) from permanent auth failures.
    pub async fn try_silent_reauth(mut self) -> ReauthOutcome {
        // If another task is already renewing the token, wait for it instead of sending duplicate POST /oauth/token
        if *self.reauth_in_flight.read() {
            let old_token = self
                .client
                .read()
                .token()
                .map(|t| t.access_token.clone());
            for _ in 0..40 {
                tokio::time::sleep(Duration::from_millis(150)).await;
                if !*self.reauth_in_flight.read() {
                    let new_token = self
                        .client
                        .read()
                        .token()
                        .map(|t| t.access_token.clone());
                    if new_token.is_some() && new_token != old_token {
                        return ReauthOutcome::Succeeded;
                    }
                    break;
                }
            }
            if *self.reauth_in_flight.read() {
                return ReauthOutcome::RetryableError("Đang gia hạn phiên đăng nhập...".to_string());
            }
        }

        let active_code = self.user.read().as_ref().map(|u| u.student_code.clone());
        let creds = self.session_credentials.read().clone().or_else(|| {
            let accounts = load_saved_accounts();
            if let Some(ref code) = active_code {
                accounts
                    .into_iter()
                    .find(|a| a.student_code.eq_ignore_ascii_case(code))
                    .map(|a| (a.student_code, a.password))
            } else {
                accounts
                    .into_iter()
                    .next()
                    .map(|a| (a.student_code, a.password))
            }
        });

        let Some((u, p)) = creds else {
            return ReauthOutcome::PermanentFailure(
                "Phiên đăng nhập hết hạn và chưa lưu mật khẩu để tự gia hạn. Hãy đăng nhập lại."
                    .to_string(),
            );
        };

        self.reauth_in_flight.set(true);
        let mut cli = self.client.read().clone();
        let outcome = match cli.login(&u, &p).await {
            Ok(token) => {
                if let Some(user) = self.user.read().clone() {
                    let _ = storage::save_session(&SavedSession {
                        base_url: cli.base_url().to_string(),
                        token,
                        user,
                    });
                }
                self.session_credentials.set(Some((u, p)));
                self.client.set(cli);
                tlu_core::log_info(
                    tlu_core::LogCategory::Auth,
                    "✓ Đã tự xin token mới thành công từ tài khoản đã lưu",
                    "",
                );
                if *self.hunt_running.read() {
                    self.push_hunt_log("✓ Đã tự xin token mới thành công — tiếp tục săn môn");
                }
                ReauthOutcome::Succeeded
            }
            Err(e) if is_retryable_error(&e) => ReauthOutcome::RetryableError(e.to_string()),
            Err(e) => ReauthOutcome::PermanentFailure(e.to_string()),
        };
        self.reauth_in_flight.set(false);
        outcome
    }

    /// Load semester metadata + course hours once on demand (shared by Schedule, Exams, Registration).
    /// Immediately stops and returns `Err(TluError::SessionExpired)` on HTTP 401 so we never cascade
    /// into extra failed GET requests with an expired token.
    async fn ensure_semesters_loaded(&mut self) -> Result<Option<tlu_core::Semester>, TluError> {
        if !self.semesters.read().is_empty() {
            let sem_id = *self.selected_semester_id.read();
            let list = self.semesters.read().clone();
            return Ok(list
                .iter()
                .find(|s| s.id == sem_id)
                .cloned()
                .or_else(|| list.first().cloned()));
        }

        let cli = self.client.read().clone();
        let current_sem = match cli.get_current_semester().await {
            Ok(sem) => Some(sem),
            Err(TluError::SessionExpired) => return Err(TluError::SessionExpired),
            Err(_) => None,
        };
        let years = match cli.get_school_years().await {
            Ok(y) => y,
            Err(TluError::SessionExpired) => return Err(TluError::SessionExpired),
            Err(_) => Vec::new(),
        };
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

        match cli.get_course_hours().await {
            Ok(hours) => self.course_hours.set(hours),
            Err(TluError::SessionExpired) => return Err(TluError::SessionExpired),
            Err(_) => {}
        }

        if let Some(ref sem) = target_sem {
            self.selected_semester_id.set(sem.id);
            self.selected_week
                .set(academic_week_for_date(sem, today_vn()));
        }
        Ok(target_sem)
    }

    /// Lazily load ONLY the data required for `tab` if not yet fetched.
    /// In `rush_mode`, `AppTab::Registration` does NOT auto-fetch `findByPeriod` so zero
    /// extra traffic is sent during registration rush hour.
    pub async fn ensure_tab_loaded(mut self, tab: AppTab) {
        if !*self.is_authenticated.read() {
            return;
        }
        let already = match tab {
            AppTab::Schedule => *self.schedule_loaded.read(),
            AppTab::Exams => *self.exams_loaded.read(),
            AppTab::Registration => {
                *self.reg_loaded.read()
                    || (*self.rush_mode.read()
                        && (self.registration.read().is_some()
                            || !self.pinned_courses.read().is_empty()))
            }
            AppTab::Tuition => *self.tuition_loaded.read(),
            AppTab::Grades => *self.grades_loaded.read(),
        };
        if already {
            return;
        }
        self.load_tab_data(tab).await;
    }

    /// Refresh ONLY the currently active tab (instead of firing 11 API requests across all tabs).
    pub async fn refresh_active_tab(mut self) {
        let tab = *self.active_tab.read();
        self.load_tab_data(tab).await;
    }

    async fn load_tab_data_once(&mut self, tab: AppTab) -> Result<(), TluError> {
        let cli = self.client.read().clone();

        match tab {
            AppTab::Schedule => {
                if let Some(sem) = self.ensure_semesters_loaded().await? {
                    let list = cli.get_schedule(sem.id).await?;
                    self.courses.set(list);
                    self.schedule_loaded.set(true);
                    self.sync_notifications();
                }
            }
            AppTab::Exams => {
                if let Some(sem) = self.ensure_semesters_loaded().await? {
                    self.load_exams_for_semester_inner(sem.id).await?;
                    self.exams_loaded.set(true);
                }
            }
            AppTab::Registration => {
                let mut period_id = *self.selected_reg_period_id.read();
                if period_id == 0 {
                    if let Some(sem) = self.ensure_semesters_loaded().await? {
                        if let Some(p) = pick_main_register_period(&sem.register_periods) {
                            period_id = p.id;
                            self.selected_reg_period_id.set(period_id);
                        }
                    }
                }
                if period_id != 0 {
                    self.fetch_registration_for_period_inner(period_id).await?;
                    self.reg_loaded.set(true);
                }
            }
            AppTab::Tuition => {
                let t = cli.get_tuition().await?;
                self.tuition.set(Some(t));
                self.tuition_loaded.set(true);
            }
            AppTab::Grades => {
                let loaded_grades = cli.get_grades().await?;
                self.grades.set(loaded_grades.clone());
                self.grades_loaded.set(true);

                match cli.get_education_program(&loaded_grades).await {
                    Ok(prog) => {
                        let cls_code = prog.program_info.class_code.clone();
                        if !cls_code.is_empty() {
                            let active_code = {
                                let mut u_guard = self.user.write();
                                if let Some(ref mut u) = *u_guard {
                                    if u.class_name.is_empty() {
                                        u.class_name = cls_code.clone();
                                        let _ = storage::save_last_profile(u);
                                    }
                                    Some(u.student_code.clone())
                                } else {
                                    None
                                }
                            };
                            if let Some(code) = active_code {
                                let maybe_acc = self
                                    .saved_accounts
                                    .read()
                                    .iter()
                                    .find(|a| a.student_code.eq_ignore_ascii_case(&code))
                                    .cloned();
                                if let Some(mut acc) = maybe_acc {
                                    if acc.class_name.is_empty() {
                                        acc.class_name = cls_code;
                                        if let Ok(updated) = upsert_saved_account(acc) {
                                            self.saved_accounts.set(updated);
                                        }
                                    }
                                }
                            }
                        }
                        self.education_program.set(Some(prog));
                    }
                    Err(TluError::SessionExpired) => return Err(TluError::SessionExpired),
                    Err(_) => {}
                }
            }
        }
        Ok(())
    }

    async fn load_tab_data(&mut self, tab: AppTab) {
        if *self.tab_load_in_flight.read() == Some(tab) {
            return;
        }
        self.tab_load_in_flight.set(Some(tab));
        self.loading.set(true);
        self.error_banner.set(None);

        let res = self.load_tab_data_once(tab).await;
        match res {
            Ok(()) => {}
            Err(TluError::SessionExpired) => {
                tlu_core::log_info(
                    tlu_core::LogCategory::Auth,
                    "Phiên hết hạn (401) — đang tự gia hạn token cho tab hiện tại",
                    "",
                );
                match self.try_silent_reauth().await {
                    ReauthOutcome::Succeeded => {
                        if let Err(e) = self.load_tab_data_once(tab).await {
                            self.handle_tab_load_error(tab, e);
                        }
                    }
                    ReauthOutcome::RetryableError(err) => {
                        self.error_banner.set(Some(format!(
                            "Cổng trường đang nghẽn khi gia hạn phiên: {err}"
                        )));
                    }
                    ReauthOutcome::PermanentFailure(reason) => {
                        self.error_banner.set(Some(reason));
                    }
                }
            }
            Err(e) => {
                self.handle_tab_load_error(tab, e);
            }
        }

        self.tab_load_in_flight.set(None);
        self.loading.set(false);
    }

    fn handle_tab_load_error(&mut self, tab: AppTab, err: TluError) {
        if tab == AppTab::Registration {
            let period_id = *self.selected_reg_period_id.read();
            if let Ok(Some(cached)) = storage::load_registration_cache(Some(period_id))
                .or_else(|_| storage::load_registration_cache(None))
            {
                let label = format_cache_time(cached.saved_at_ms);
                self.reg_cache_label.set(Some(label));
                self.reg_from_offline_cache.set(true);
                self.registration.set(Some(cached.data));
                return;
            }
        }
        self.error_banner.set(Some(err.to_string()));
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

        self.loading.set(true);
        self.error_banner.set(None);
        let cli = self.client.read().clone();
        let res = match cli.get_schedule(semester_id).await {
            Ok(list) => {
                self.courses.set(list);
                self.load_exams_for_semester_inner(semester_id).await
            }
            Err(e) => Err(e),
        };
        if let Err(TluError::SessionExpired) = res {
            if matches!(self.try_silent_reauth().await, ReauthOutcome::Succeeded) {
                let retry_cli = self.client.read().clone();
                match retry_cli.get_schedule(semester_id).await {
                    Ok(list) => {
                        self.courses.set(list);
                        let _ = self.load_exams_for_semester_inner(semester_id).await;
                    }
                    Err(e) => self.error_banner.set(Some(e.to_string())),
                }
            } else {
                self.error_banner
                    .set(Some(TluError::SessionExpired.to_string()));
            }
        } else if let Err(e) = res {
            self.error_banner.set(Some(e.to_string()));
        }
        self.sync_notifications();
        self.loading.set(false);
    }

    async fn load_exams_for_semester_inner(&mut self, semester_id: i64) -> Result<(), TluError> {
        let cli = self.client.read().clone();
        match cli.get_exam_periods(semester_id).await {
            Ok(periods) => {
                let picked_id = pick_main_exam_period(&periods).map(|p| p.id).unwrap_or(0);
                self.exam_periods.set(periods);
                self.selected_exam_period_id.set(picked_id);
                if picked_id != 0 {
                    let round = *self.selected_exam_round.read();
                    match cli.get_exam_rooms(semester_id, picked_id, round).await {
                        Ok(rooms) => {
                            self.exam_rooms.set(rooms);
                            self.sync_notifications();
                        }
                        Err(TluError::SessionExpired) => return Err(TluError::SessionExpired),
                        Err(_) => {}
                    }
                } else {
                    self.exam_rooms.set(Vec::new());
                }
                Ok(())
            }
            Err(TluError::SessionExpired) => Err(TluError::SessionExpired),
            Err(_) => {
                self.exam_periods.set(Vec::new());
                self.exam_rooms.set(Vec::new());
                Ok(())
            }
        }
    }

    pub async fn load_exam_rooms(mut self, period_id: i64, round: u8) {
        self.selected_exam_period_id.set(period_id);
        self.selected_exam_round.set(round);
        let sem_id = *self.selected_semester_id.read();
        let cli = self.client.read().clone();
        self.loading.set(true);
        self.error_banner.set(None);
        match cli.get_exam_rooms(sem_id, period_id, round).await {
            Ok(rooms) => {
                self.exam_rooms.set(rooms);
                self.sync_notifications();
            }
            Err(TluError::SessionExpired) => {
                if matches!(self.try_silent_reauth().await, ReauthOutcome::Succeeded) {
                    let retry_cli = self.client.read().clone();
                    match retry_cli.get_exam_rooms(sem_id, period_id, round).await {
                        Ok(rooms) => {
                            self.exam_rooms.set(rooms);
                            self.sync_notifications();
                        }
                        Err(e) => self.error_banner.set(Some(e.to_string())),
                    }
                } else {
                    self.error_banner
                        .set(Some(TluError::SessionExpired.to_string()));
                }
            }
            Err(e) => self.error_banner.set(Some(e.to_string())),
        }
        self.loading.set(false);
    }

    async fn fetch_registration_for_period_inner(&mut self, period_id: i64) -> Result<(), TluError> {
        self.selected_reg_period_id.set(period_id);
        let Some(person_id) = self.user.read().as_ref().map(|u| u.person_id) else {
            return Ok(());
        };
        let cli = self.client.read().clone();
        let data = cli.get_registration_data(person_id, period_id).await?;
        if let Ok(cached) = storage::save_registration_cache(&data) {
            self.reg_cache_label
                .set(Some(format_cache_time(cached.saved_at_ms)));
        }
        self.reg_from_offline_cache.set(false);
        self.registration.set(Some(data));
        Ok(())
    }

    pub async fn load_registration_for_period(mut self, period_id: i64) {
        self.loading.set(true);
        self.error_banner.set(None);
        match self.fetch_registration_for_period_inner(period_id).await {
            Ok(()) => {}
            Err(TluError::SessionExpired) => {
                if matches!(self.try_silent_reauth().await, ReauthOutcome::Succeeded) {
                    if let Err(e) = self.fetch_registration_for_period_inner(period_id).await {
                        self.handle_tab_load_error(AppTab::Registration, e);
                    }
                } else {
                    self.handle_tab_load_error(AppTab::Registration, TluError::SessionExpired);
                }
            }
            Err(e) => {
                self.handle_tab_load_error(AppTab::Registration, e);
            }
        }
        self.loading.set(false);
    }

    /// Strict sequential, wait-for-response course hunter:
    /// - Sends strictly 1 `POST add-register` request at a time and awaits its full response
    ///   (never overlaps or duplicates requests, avoiding server congestion & package resets).
    /// - ONLY retries a course when the server actually returns an error; on success it immediately
    ///   commits the class and moves on to the next pinned course.
    /// - Rotates mirror ONLY after a network/5xx error response, and silently re-authenticates on 401.
    pub async fn start_or_stop_auto_hunt(mut self) {
        if *self.hunt_running.read() {
            self.hunt_running.set(false);
            self.hunt_status.set(Some("Đã dừng săn môn".to_string()));
            self.push_hunt_log("Đã dừng săn môn theo yêu cầu");
            return;
        }

        if self.pinned_courses.read().is_empty() {
            self.toast_message.set(Some(
                "Hãy bấm \"Ghim\" ở các lớp muốn đăng ký trước khi săn môn.".to_string(),
            ));
            return;
        }

        let Some(person_id) = self.user.read().as_ref().map(|u| u.person_id) else {
            self.error_banner
                .set(Some("Chưa có thông tin sinh viên.".to_string()));
            return;
        };

        self.hunt_running.set(true);
        self.hunt_status
            .set(Some("Đang bắt đầu gửi danh sách môn đã ghim...".to_string()));
        self.push_hunt_log("Bắt đầu săn môn tuần tự (chỉ gửi lại khi server báo lỗi)");

        let mut round_no: u32 = 0;
        let mut consecutive_errors: u32 = 0;

        while *self.hunt_running.read() {
            let pinned_snapshot = self.pinned_courses.read().clone();
            if pinned_snapshot.is_empty() {
                self.hunt_status
                    .set(Some("Hoàn tất! Đã đăng ký đủ tất cả môn đã ghim.".to_string()));
                self.push_hunt_log("Hoàn tất săn toàn bộ danh sách môn đã ghim!");
                self.toast_message
                    .set(Some("Đã săn thành công toàn bộ môn đã ghim!".to_string()));
                break;
            }

            round_no += 1;
            let active_period_id = *self.selected_reg_period_id.read();
            let mut any_error_to_retry = false;
            let mut only_full_errors = true;

            for pinned in pinned_snapshot {
                if !*self.hunt_running.read() {
                    break;
                }

                let cls = pinned.class.clone();
                let period_id = if pinned.period_id != 0 {
                    pinned.period_id
                } else {
                    active_period_id
                };

                self.hunt_status.set(Some(format!(
                    "Vòng #{round_no}: đang gửi {} (đợi phản hồi)...",
                    cls.subject_name
                )));

                // Strictly 1 single POST in-flight — await full server response before doing anything else!
                let cli = self.client.read().clone();
                match cli
                    .register_course_single_attempt(person_id, period_id, &cls.raw_json)
                    .await
                {
                    Ok(res) => {
                        consecutive_errors = 0;
                        self.unpin_class_by_id(cls.id);
                        self.push_hunt_log(format!(
                            "✓ {} THÀNH CÔNG: {}",
                            cls.subject_name, res.message
                        ));
                        if let Some(ref mut data) = *self.registration.write() {
                            for s in &mut data.subjects {
                                for c in &mut s.classes {
                                    if c.id == cls.id {
                                        c.is_selected = true;
                                        c.number_student += 1;
                                    }
                                }
                            }
                        }
                    }
                    Err(TluError::SessionExpired) => {
                        any_error_to_retry = true;
                        only_full_errors = false;
                        self.hunt_status.set(Some(
                            "Cổng trường vừa reset phiên — đang tự xin token mới...".to_string(),
                        ));
                        self.push_hunt_log("Phiên đăng nhập bị reset — đang tự xin token mới...");
                        match self.try_silent_reauth().await {
                            ReauthOutcome::Succeeded => {
                                consecutive_errors = 0;
                                // Break inner loop to restart cleanly with the fresh token from the first remaining class
                                break;
                            }
                            ReauthOutcome::RetryableError(err) => {
                                consecutive_errors = (consecutive_errors + 1).min(3);
                                self.push_hunt_log(format!(
                                    "Cổng nghẽn khi xin token mới ({err}) → chờ rồi thử lại"
                                ));
                                // Do not send other classes with the expired token; wait backoff then retry
                                break;
                            }
                            ReauthOutcome::PermanentFailure(reason) => {
                                self.push_hunt_log(format!("Không thể tự gia hạn phiên: {reason}"));
                                self.error_banner.set(Some(reason));
                                self.hunt_running.set(false);
                                break;
                            }
                        }
                    }
                    Err(e) => {
                        let msg_l = e.to_string().to_lowercase();
                        let is_full_err = msg_l.contains("đầy")
                            || msg_l.contains("full")
                            || msg_l.contains("hết chỗ");
                        let is_already_done = msg_l.contains("đã đăng ký")
                            || msg_l.contains("da dang ky")
                            || msg_l.contains("tồn tại");

                        let is_not_open = msg_l.contains("chưa đến")
                            || msg_l.contains("chua den")
                            || msg_l.contains("ngoài thời gian")
                            || msg_l.contains("ngoai thoi gian")
                            || msg_l.contains("chưa mở")
                            || msg_l.contains("chua mo")
                            || msg_l.contains("hệ thống")
                            || msg_l.contains("he thong")
                            || msg_l.contains("quá tải")
                            || msg_l.contains("qua tai")
                            || msg_l.contains("thử lại")
                            || msg_l.contains("thu lai");

                        if is_already_done {
                            self.unpin_class_by_id(cls.id);
                            self.push_hunt_log(format!("✓ {} đã được đăng ký trước đó", cls.code));
                        } else if is_retryable_error(&e) {
                            any_error_to_retry = true;
                            only_full_errors = false;
                            consecutive_errors = (consecutive_errors + 1).min(3);
                            self.push_hunt_log(format!(
                                "Lỗi {} ({}) → chờ gửi lại",
                                cls.code, e
                            ));
                        } else if is_not_open {
                            any_error_to_retry = true;
                            only_full_errors = false;
                            self.push_hunt_log(format!(
                                "Chờ mở cổng cho {} ({}) → thử lại sau khi phản hồi",
                                cls.code, e
                            ));
                        } else if is_full_err {
                            any_error_to_retry = true;
                            self.push_hunt_log(format!(
                                "{} đang đầy lớp → chờ 5s kiểm tra lại",
                                cls.code
                            ));
                        } else {
                            // Permanent rule error (e.g. prerequisite or conflict) -> stop retrying this class
                            self.unpin_class_by_id(cls.id);
                            self.push_hunt_log(format!(
                                "Bỏ qua {} do quy định trường: {}",
                                cls.code, e
                            ));
                        }
                    }
                }
            }

            if !*self.hunt_running.read() || self.pinned_courses.read().is_empty() {
                continue;
            }

            if !any_error_to_retry {
                break;
            }

            // Only wait and retry because the previous attempt returned an error
            let base_wait_ms = if only_full_errors { 5000 } else { 2000 };
            let wait_ms = backoff_delay_ms(base_wait_ms, consecutive_errors);
            self.hunt_status.set(Some(format!(
                "Chờ {:.1}s rồi gửi lại các môn bị lỗi...",
                wait_ms as f64 / 1000.0
            )));

            let ticks = (wait_ms / 250).max(1);
            for _ in 0..ticks {
                if !*self.hunt_running.read() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }

        self.hunt_running.set(false);
    }

    pub async fn toggle_register_class(mut self, class_id: i64, currently_selected: bool) {
        let period_id = *self.selected_reg_period_id.read();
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
            cli.register_course_single_attempt(person_id, period_id, &payload)
                .await
        };

        match res {
            Ok(action) => {
                if !currently_selected {
                    self.unpin_class_by_id(class_id);
                }
                if let Some(ref mut data) = *self.registration.write() {
                    for s in &mut data.subjects {
                        for c in &mut s.classes {
                            if c.id == class_id {
                                c.is_selected = !currently_selected;
                                if currently_selected {
                                    c.number_student = (c.number_student - 1).max(0);
                                } else {
                                    c.number_student += 1;
                                }
                            }
                        }
                    }
                }
                self.toast_message.set(Some(action.message));
            }
            Err(TluError::SessionExpired) => {
                if matches!(self.try_silent_reauth().await, ReauthOutcome::Succeeded) {
                    let retry_cli = self.client.read().clone();
                    let retry = if currently_selected {
                        retry_cli.cancel_course(person_id, period_id, &payload).await
                    } else {
                        retry_cli
                            .register_course_single_attempt(person_id, period_id, &payload)
                            .await
                    };
                    match retry {
                        Ok(action) => {
                            if !currently_selected {
                                self.unpin_class_by_id(class_id);
                            }
                            if let Some(ref mut data) = *self.registration.write() {
                                for s in &mut data.subjects {
                                    for c in &mut s.classes {
                                        if c.id == class_id {
                                            c.is_selected = !currently_selected;
                                            if currently_selected {
                                                c.number_student = (c.number_student - 1).max(0);
                                            } else {
                                                c.number_student += 1;
                                            }
                                        }
                                    }
                                }
                            }
                            self.toast_message.set(Some(action.message));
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
