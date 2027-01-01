use std::time::Duration;

use chrono::{FixedOffset, TimeZone, Utc};
use dioxus::prelude::*;
use tlu_core::{
    academic_week_for_date, backoff_delay_ms, build_upcoming_reminders, clear_saved_accounts,
    is_retryable_error, load_pinned_courses_for, load_saved_accounts, pick_main_exam_period,
    pick_main_register_period, remove_saved_account, request_ios_notification_permission,
    save_pinned_courses_for, storage, sync_ios_notifications, today_vn, upsert_saved_account,
    CourseHour, EducationProgramProgress, EnrolledCourse, ExamPeriod, ExamRoom, LoginChallenge,
    PinnedCourse, RegistrationClass, RegistrationPeriodData, SavedAccountCredentials, SavedSession,
    ScheduledReminder, Semester, StudentMark, StudentUser, TluClient, TluError, TuitionSummary,
    DEFAULT_TLU_BASE_URL,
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
    /// Saved accounts stored locally for quick prefill & per-student pinned lists.
    pub saved_accounts: Signal<Vec<SavedAccountCredentials>>,
    pub show_accounts_panel: Signal<bool>,

    /// sv.tlu.edu.vn CAPTCHA challenge + prefill state for quick re-login / account switching.
    pub login_challenge: Signal<Option<LoginChallenge>>,
    pub captcha_loading: Signal<bool>,
    pub prefill_username: Signal<String>,
    pub prefill_password: Signal<String>,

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
    pub loading_subject_code: Signal<Option<String>>,
    pub batch_loading_classes: Signal<bool>,

    // Zero-config pinned list & sequential retry-only-on-error course hunter
    pub pinned_courses: Signal<Vec<PinnedCourse>>,
    pub hunt_running: Signal<bool>,
    pub hunt_status: Signal<Option<String>>,
    pub hunt_logs: Signal<Vec<String>>,

    // Zero-waste rush-hour mode & lazy per-tab loading
    pub rush_mode: Signal<bool>,
    pub schedule_loaded: Signal<bool>,
    pub exams_loaded: Signal<bool>,
    pub tuition_loaded: Signal<bool>,
    pub grades_loaded: Signal<bool>,
    pub reg_loaded: Signal<bool>,
    pub tab_load_in_flight: Signal<Option<AppTab>>,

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
            // Only restore sessions belonging to sv.tlu.edu.vn (ignore legacy sinhvien1 OAuth tokens)
            if saved.base_url.contains("sv.tlu.edu.vn") && saved.token.token_type == "Cookie" {
                initial_client = TluClient::with_token(saved.base_url.clone(), saved.token);
                initial_user = Some(saved.user);
                is_auth = true;
            }
        }

        let initial_saved_accounts = load_saved_accounts();
        let active_code = initial_user.as_ref().map(|u| u.student_code.as_str());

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
            saved_accounts: use_signal(|| initial_saved_accounts),
            show_accounts_panel: use_signal(|| false),
            login_challenge: use_signal(|| None),
            captcha_loading: use_signal(|| false),
            prefill_username: use_signal(String::new),
            prefill_password: use_signal(String::new),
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
            loading_subject_code: use_signal(|| None),
            batch_loading_classes: use_signal(|| false),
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
            format!(
                "Đồng bộ thông báo: {} mục ({scheduled} lịch hẹn iOS)",
                reminders.len()
            ),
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

    pub fn remove_saved_account_entry(mut self, student_code: String, base_url: String) {
        if let Ok(updated) = remove_saved_account(&student_code, &base_url) {
            self.saved_accounts.set(updated);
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
        self.prefill_username.set(String::new());
        self.prefill_password.set(String::new());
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
        self.loading_subject_code.set(None);
    }

    pub fn logout(mut self) {
        let _ = storage::clear_session();
        self.clear_active_user_memory();
        self.is_authenticated.set(false);
        self.user.set(None);
        self.client.set(TluClient::default());
        self.login_challenge.set(None);
        self.show_notifications_panel.set(false);
        self.show_accounts_panel.set(false);
        self.error_banner.set(None);
        self.toast_message.set(None);
    }

    /// Fetch a fresh CAPTCHA image & `__RequestVerificationToken` from `sv.tlu.edu.vn`.
    pub async fn refresh_login_challenge(mut self) {
        if *self.captcha_loading.read() {
            return;
        }
        self.captcha_loading.set(true);
        let mut cli = TluClient::new(DEFAULT_TLU_BASE_URL);
        match cli.prepare_login_challenge().await {
            Ok(challenge) => {
                self.client.set(cli);
                self.login_challenge.set(Some(challenge));
            }
            Err(e) => {
                self.error_banner.set(Some(e.to_string()));
            }
        }
        self.captcha_loading.set(false);
    }

    /// Pre-fill a saved account on the Login screen and load a fresh CAPTCHA so switching
    /// accounts on `sv.tlu.edu.vn` only requires typing the 4-character CAPTCHA.
    pub async fn prepare_switch_account(mut self, acc: SavedAccountCredentials) {
        self.show_accounts_panel.set(false);
        self.prefill_username.set(acc.student_code.clone());
        self.prefill_password.set(acc.password.clone());
        self.logout();
        self.toast_message.set(Some(format!(
            "Đã điền sẵn {} ({}) — nhập mã xác thực để vào cổng sv.tlu.edu.vn.",
            if acc.student_name.is_empty() {
                &acc.student_code
            } else {
                &acc.student_name
            },
            acc.student_code
        )));
        self.refresh_login_challenge().await;
    }

    async fn handle_session_expired(&mut self) {
        let active_code = self.user.read().as_ref().map(|u| u.student_code.clone());
        if let Some(code) = active_code {
            if let Some(acc) = load_saved_accounts()
                .into_iter()
                .find(|a| a.student_code.eq_ignore_ascii_case(&code))
            {
                self.prefill_username.set(acc.student_code);
                self.prefill_password.set(acc.password);
            } else {
                self.prefill_username.set(code);
            }
        }
        self.logout();
        self.error_banner.set(Some(
            "Phiên sv.tlu.edu.vn đã hết hạn — vui lòng nhập mã xác thực để đăng nhập lại."
                .to_string(),
        ));
        self.refresh_login_challenge().await;
    }

    pub async fn login_and_load(
        mut self,
        username: String,
        password: String,
        captcha: String,
        direct_to_registration: bool,
    ) {
        self.loading.set(true);
        self.error_banner.set(None);
        self.toast_message.set(None);

        let verification_token = self
            .login_challenge
            .read()
            .as_ref()
            .map(|c| c.verification_token.clone())
            .unwrap_or_default();

        let mut cli = self.client.read().clone();
        match cli
            .login_with_captcha(&username, &password, &captcha, &verification_token)
            .await
        {
            Ok(token) => {
                let profile_res = if direct_to_registration {
                    if let Some(cached_user) = storage::load_last_profile(&username) {
                        Ok(cached_user)
                    } else {
                        cli.get_current_user(&username).await
                    }
                } else {
                    cli.get_current_user(&username).await
                };

                match profile_res {
                    Ok(mut profile) => {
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

                        let creds = SavedAccountCredentials {
                            person_id: profile.person_id,
                            student_code: active_code.clone(),
                            student_name: profile.full_name.clone(),
                            class_name: profile.class_name.clone(),
                            password: password.clone(),
                            base_url: resolved_url,
                        };
                        if let Ok(updated_list) = upsert_saved_account(creds.clone()) {
                            self.saved_accounts.set(updated_list);
                        }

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
                        self.login_challenge.set(None);

                        if direct_to_registration {
                            self.rush_mode.set(true);
                            self.active_tab.set(AppTab::Registration);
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
                self.loading.set(false);
                // Always fetch a fresh CAPTCHA after a failed login attempt
                self.refresh_login_challenge().await;
                return;
            }
        }
        self.loading.set(false);
    }

    async fn ensure_semesters_loaded(&mut self) -> Result<Option<Semester>, TluError> {
        if !self.semesters.read().is_empty() {
            let sem_id = *self.selected_semester_id.read();
            let list = self.semesters.read().clone();
            return Ok(list
                .iter()
                .find(|s| s.id == sem_id)
                .cloned()
                .or_else(|| list.first().cloned()));
        }

        let mut cli = self.client.read().clone();
        let sems = cli.get_semesters().await?;
        self.client.set(cli);

        let target_sem = sems
            .iter()
            .find(|s| s.is_current)
            .cloned()
            .or_else(|| sems.first().cloned());

        self.semesters.set(sems);
        self.course_hours.set(CourseHour::default_tlu_hours());

        if let Some(ref sem) = target_sem {
            self.selected_semester_id.set(sem.id);
            self.selected_week
                .set(academic_week_for_date(sem, today_vn()));
        }
        Ok(target_sem)
    }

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

    pub async fn refresh_active_tab(mut self) {
        let tab = *self.active_tab.read();
        self.load_tab_data(tab).await;
    }

    async fn load_tab_data_once(&mut self, tab: AppTab) -> Result<(), TluError> {
        let student_code = self
            .user
            .read()
            .as_ref()
            .map(|u| u.student_code.clone())
            .unwrap_or_default();

        match tab {
            AppTab::Schedule | AppTab::Exams => {
                if let Some(sem) = self.ensure_semesters_loaded().await? {
                    let mut cli = self.client.read().clone();
                    let (courses, exams) = cli
                        .get_schedule_and_exams(sem.id, sem.start_date, &student_code)
                        .await?;
                    let periods = cli.get_exam_periods(sem.id).await.unwrap_or_default();
                    self.client.set(cli);

                    self.courses.set(courses);
                    self.exam_rooms.set(exams);
                    let picked_id = pick_main_exam_period(&periods).map(|p| p.id).unwrap_or(sem.id);
                    self.exam_periods.set(periods);
                    self.selected_exam_period_id.set(picked_id);
                    self.schedule_loaded.set(true);
                    self.exams_loaded.set(true);
                    self.sync_notifications();
                }
            }
            AppTab::Registration => {
                let mut period_id = *self.selected_reg_period_id.read();
                let mut cli = self.client.read().clone();
                if self.semesters.read().is_empty() || period_id == 0 {
                    if let Ok(reg_sems) = cli.get_registration_periods().await {
                        if !reg_sems.is_empty() {
                            if period_id == 0 {
                                period_id = reg_sems
                                    .iter()
                                    .find(|s| s.is_current)
                                    .or_else(|| reg_sems.first())
                                    .map(|s| s.id)
                                    .unwrap_or(0);
                                self.selected_reg_period_id.set(period_id);
                            }
                            if self.semesters.read().is_empty() {
                                self.semesters.set(reg_sems);
                            }
                        }
                    }
                }
                self.client.set(cli);

                if period_id != 0 {
                    self.fetch_registration_for_period_inner(period_id).await?;
                    self.reg_loaded.set(true);
                }
            }
            AppTab::Tuition => {
                let mut cli = self.client.read().clone();
                let t = cli.get_tuition().await?;
                self.client.set(cli);
                self.tuition.set(Some(t));
                self.tuition_loaded.set(true);
            }
            AppTab::Grades => {
                let mut cli = self.client.read().clone();
                let (loaded_grades, inferred_class) = cli.get_grades().await?;
                self.grades.set(loaded_grades.clone());
                self.grades_loaded.set(true);

                if !inferred_class.is_empty() {
                    let active_code = {
                        let mut u_guard = self.user.write();
                        if let Some(ref mut u) = *u_guard {
                            if u.class_name.is_empty() {
                                u.class_name = inferred_class.clone();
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
                                acc.class_name = inferred_class.clone();
                                if let Ok(updated) = upsert_saved_account(acc) {
                                    self.saved_accounts.set(updated);
                                }
                            }
                        }
                    }
                }

                let class_for_ctk = self
                    .user
                    .read()
                    .as_ref()
                    .map(|u| u.class_name.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(inferred_class);

                match cli
                    .get_education_program(&loaded_grades, &class_for_ctk)
                    .await
                {
                    Ok(prog) => {
                        self.education_program.set(Some(prog));
                    }
                    Err(TluError::SessionExpired) => {
                        self.client.set(cli);
                        return Err(TluError::SessionExpired);
                    }
                    Err(_) => {}
                }
                self.client.set(cli);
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

        match self.load_tab_data_once(tab).await {
            Ok(()) => {}
            Err(TluError::SessionExpired) => {
                self.tab_load_in_flight.set(None);
                self.loading.set(false);
                self.handle_session_expired().await;
                return;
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
        let sem_start_ms = self
            .semesters
            .read()
            .iter()
            .find(|s| s.id == semester_id)
            .map(|s| {
                self.selected_week
                    .set(academic_week_for_date(s, today_vn()));
                s.start_date
            })
            .unwrap_or(0);

        let student_code = self
            .user
            .read()
            .as_ref()
            .map(|u| u.student_code.clone())
            .unwrap_or_default();

        self.loading.set(true);
        self.error_banner.set(None);
        let mut cli = self.client.read().clone();
        match cli
            .get_schedule_and_exams(semester_id, sem_start_ms, &student_code)
            .await
        {
            Ok((courses, exams)) => {
                self.client.set(cli);
                self.courses.set(courses);
                self.exam_rooms.set(exams);
                self.sync_notifications();
            }
            Err(TluError::SessionExpired) => {
                self.loading.set(false);
                self.handle_session_expired().await;
                return;
            }
            Err(e) => self.error_banner.set(Some(e.to_string())),
        }
        self.loading.set(false);
    }

    pub async fn load_exam_rooms(mut self, period_id: i64, round: u8) {
        self.selected_exam_period_id.set(period_id);
        self.selected_exam_round.set(round);
        let sem_id = *self.selected_semester_id.read();
        if sem_id != 0 {
            self.switch_semester(sem_id).await;
        }
    }

    async fn fetch_registration_for_period_inner(&mut self, period_id: i64) -> Result<(), TluError> {
        self.selected_reg_period_id.set(period_id);
        let mut cli = self.client.read().clone();
        let data = cli.get_registration_data(period_id).await?;
        let detected_cls = cli.detected_class_name().trim().to_string();
        self.client.set(cli);
        if !detected_cls.is_empty() {
            if let Some(ref mut u) = *self.user.write() {
                if u.class_name.trim().is_empty() {
                    u.class_name = detected_cls;
                }
            }
        }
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
                self.loading.set(false);
                self.handle_session_expired().await;
                return;
            }
            Err(e) => {
                self.handle_tab_load_error(AppTab::Registration, e);
            }
        }
        self.loading.set(false);
    }

    /// Lazily load open class sections + weekly timetables for a specific subject when expanded.
    pub async fn load_classes_for_subject(self, subject_code: String) {
        self.load_classes_for_subject_with_limit(subject_code, None).await;
    }

    async fn load_classes_for_subject_with_limit(
        mut self,
        subject_code: String,
        max_detail_fetches: Option<usize>,
    ) {
        if self.loading_subject_code.read().as_deref() == Some(subject_code.as_str()) {
            return;
        }
        let period_id = *self.selected_reg_period_id.read();
        if period_id == 0 {
            return;
        }
        let target_subj = self.registration.read().as_ref().and_then(|d| {
            d.subjects
                .iter()
                .find(|s| s.subject_code == subject_code)
                .cloned()
        });
        let Some(subj) = target_subj else {
            return;
        };
        if subj.classes_loaded && max_detail_fetches.is_some() {
            return;
        }
        if subj.classes_loaded
            && subj.classes.iter().all(|c| !c.timetables.is_empty() || c.is_selected)
        {
            return;
        }

        let sem_start_ms = self
            .semesters
            .read()
            .iter()
            .find(|s| s.id == period_id)
            .map(|s| s.start_date)
            .unwrap_or(0);
        let student_class = self
            .user
            .read()
            .as_ref()
            .map(|u| u.class_name.trim().to_string())
            .unwrap_or_default();

        self.loading_subject_code.set(Some(subject_code.clone()));
        let mut cli = self.client.read().clone();
        match cli
            .get_classes_for_subject_fast(
                period_id,
                &subj,
                sem_start_ms,
                &student_class,
                max_detail_fetches,
            )
            .await
        {
            Ok(open_classes) => {
                self.client.set(cli);
                let mut updated_cache = None;
                if let Some(ref mut data) = *self.registration.write() {
                    if let Some(slot) = data
                        .subjects
                        .iter_mut()
                        .find(|s| s.subject_code == subject_code)
                    {
                        for cls in open_classes {
                            if let Some(existing) =
                                slot.classes.iter_mut().find(|e| e.code == cls.code)
                            {
                                if existing.timetables.is_empty() && !cls.timetables.is_empty() {
                                    existing.timetables = cls.timetables;
                                }
                            } else {
                                slot.classes.push(cls);
                            }
                        }
                        slot.classes_loaded = true;
                    }
                    updated_cache = Some(data.clone());
                }
                if let Some(ref data) = updated_cache {
                    if let Ok(cached) = storage::save_registration_cache(data) {
                        self.reg_cache_label
                            .set(Some(format_cache_time(cached.saved_at_ms)));
                    }
                }
            }
            Err(TluError::SessionExpired) => {
                self.loading_subject_code.set(None);
                self.handle_session_expired().await;
                return;
            }
            Err(e) => {
                self.error_banner.set(Some(e.to_string()));
            }
        }
        self.loading_subject_code.set(None);
    }

    /// Sequentially load open classes for multiple expanded subjects without flooding `sv.tlu.edu.vn`.
    pub async fn load_classes_for_subjects(
        mut self,
        subject_codes: Vec<String>,
        max_detail_fetches: Option<usize>,
    ) {
        if *self.batch_loading_classes.read() {
            return;
        }
        self.batch_loading_classes.set(true);
        for code in subject_codes {
            if !*self.is_authenticated.read() {
                break;
            }
            if code.is_empty() {
                continue;
            }
            let already_loaded = self
                .registration
                .read()
                .as_ref()
                .and_then(|d| d.subjects.iter().find(|s| s.subject_code == code))
                .map(|s| s.classes_loaded)
                .unwrap_or(true);
            if already_loaded {
                continue;
            }
            self.load_classes_for_subject_with_limit(code, max_detail_fetches)
                .await;
        }
        self.batch_loading_classes.set(false);
    }

    /// Strict sequential, wait-for-response course hunter for `sv.tlu.edu.vn`:
    /// Sends strictly 1 `POST /dang-ky-hoc-phan.html` at a time and retries ONLY on error.
    pub async fn start_or_stop_auto_hunt(mut self) {
        if *self.hunt_running.read() {
            self.hunt_running.set(false);
            self.hunt_status.set(Some("Đã dừng săn môn".to_string()));
            self.push_hunt_log("Đã dừng săn môn theo yêu cầu");
            return;
        }

        if self.pinned_courses.read().is_empty() {
            self.toast_message.set(Some(
                "Hãy bấm \"Ghim săn\" ở các lớp muốn đăng ký trước khi săn môn.".to_string(),
            ));
            return;
        }

        self.hunt_running.set(true);
        self.hunt_status
            .set(Some("Đang bắt đầu gửi danh sách môn đã ghim...".to_string()));
        self.push_hunt_log("Bắt đầu săn môn tuần tự trên sv.tlu.edu.vn (chỉ gửi lại khi lỗi)");

        let mut round_no: u32 = 0;
        let mut consecutive_errors: u32 = 0;
        let mut skipped_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();

        while *self.hunt_running.read() {
            let pinned_snapshot: Vec<_> = self
                .pinned_courses
                .read()
                .iter()
                .filter(|p| !skipped_ids.contains(&p.class.id))
                .cloned()
                .collect();
            if pinned_snapshot.is_empty() {
                if self.pinned_courses.read().is_empty() {
                    self.hunt_status
                        .set(Some("Hoàn tất! Đã đăng ký đủ tất cả môn đã ghim.".to_string()));
                    self.push_hunt_log("Hoàn tất săn toàn bộ danh sách môn đã ghim!");
                    self.toast_message
                        .set(Some("Đã săn thành công toàn bộ môn đã ghim!".to_string()));
                } else {
                    self.hunt_status
                        .set(Some("Đã dừng: còn môn bị từ chối bởi quy định trường (vẫn giữ ghim).".to_string()));
                }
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

                let mut cli = self.client.read().clone();
                let res = cli
                    .register_course_single_attempt(period_id, &cls.raw_json)
                    .await;
                self.client.set(cli);

                match res {
                    Ok(action) => {
                        consecutive_errors = 0;
                        self.unpin_class_by_id(cls.id);
                        self.push_hunt_log(format!(
                            "✓ {} THÀNH CÔNG: {}",
                            cls.subject_name, action.message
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
                        self.push_hunt_log(
                            "Phiên sv.tlu.edu.vn bị reset — mở màn hình nhập CAPTCHA để đăng nhập lại",
                        );
                        self.hunt_running.set(false);
                        self.handle_session_expired().await;
                        return;
                    }
                    Err(e) => {
                        let msg_l = e.to_string().to_lowercase();
                        let is_full_err = msg_l.contains("đầy")
                            || msg_l.contains("full")
                            || msg_l.contains("hết chỗ")
                            || msg_l.contains("sĩ số");
                        let is_already_done = msg_l.contains("đã đăng ký")
                            || msg_l.contains("da dang ky")
                            || msg_l.contains("tồn tại");
                        let is_not_open = msg_l.contains("chưa đến")
                            || msg_l.contains("chưa tới")
                            || msg_l.contains("không nằm trong thời gian")
                            || msg_l.contains("thời gian quy định")
                            || msg_l.contains("ngoài thời gian")
                            || msg_l.contains("hết thời gian")
                            || msg_l.contains("không được đăng ký")
                            || msg_l.contains("chưa mở")
                            || msg_l.contains("đóng cổng")
                            || msg_l.contains("hệ thống")
                            || msg_l.contains("quá tải")
                            || msg_l.contains("thử lại");

                        if is_already_done {
                            self.unpin_class_by_id(cls.id);
                            self.push_hunt_log(format!("✓ {} đã được đăng ký trước đó", cls.code));
                        } else if is_retryable_error(&e) {
                            any_error_to_retry = true;
                            only_full_errors = false;
                            consecutive_errors = (consecutive_errors + 1).min(3);
                            self.push_hunt_log(format!("Lỗi {} ({}) → chờ gửi lại", cls.code, e));
                        } else if is_not_open {
                            any_error_to_retry = true;
                            only_full_errors = false;
                            self.push_hunt_log(format!(
                                "Chưa mở cổng cho {} (vẫn giữ ghim) → chờ thử lại",
                                cls.code
                            ));
                        } else if is_full_err {
                            any_error_to_retry = true;
                            self.push_hunt_log(format!(
                                "{} đang đầy lớp → chờ 5s kiểm tra lại",
                                cls.code
                            ));
                        } else {
                            // Keep the pin intact so the user never loses their pinned list; skip only in this run.
                            skipped_ids.insert(cls.id);
                            self.push_hunt_log(format!(
                                "Tạm dừng {} do quy định trường (vẫn giữ ghim): {}",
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
        let mut cli = self.client.read().clone();
        let res = if currently_selected {
            cli.cancel_course(&payload).await
        } else {
            cli.register_course_single_attempt(period_id, &payload).await
        };
        self.client.set(cli);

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
                self.loading.set(false);
                self.handle_session_expired().await;
                return;
            }
            Err(e) => {
                self.error_banner.set(Some(e.to_string()));
            }
        }
        self.loading.set(false);
    }
}
