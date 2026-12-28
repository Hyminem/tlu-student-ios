use dioxus::prelude::*;
use tlu_core::{
    academic_week_for_date, build_demo_dataset, client::flatten_semesters, storage, today_vn,
    CourseHour, EducationProgramProgress, EnrolledCourse, ExamPeriod, ExamRoom,
    RegistrationPeriodData, SavedSession, Semester, StudentMark, StudentUser, TluClient,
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

/// Global reactive state shared across all iOS tabs via Dioxus context.
#[derive(Clone, Copy)]
pub struct AppState {
    pub is_authenticated: Signal<bool>,
    pub is_demo_mode: Signal<bool>,
    pub active_tab: Signal<AppTab>,
    pub schedule_mode: Signal<ScheduleMode>,

    pub client: Signal<TluClient>,
    pub user: Signal<Option<StudentUser>>,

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

        Self {
            is_authenticated: use_signal(|| is_auth),
            is_demo_mode: use_signal(|| false),
            active_tab: use_signal(|| AppTab::Schedule),
            schedule_mode: use_signal(|| ScheduleMode::Today),
            client: use_signal(|| initial_client),
            user: use_signal(|| initial_user),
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
            registration: use_signal(|| None),
            loading: use_signal(|| false),
            dark_mode: use_signal(|| true),
            error_banner: use_signal(|| None),
            toast_message: use_signal(|| None),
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
            .and_then(|s| s.register_periods.first())
            .map(|p| p.id)
            .unwrap_or(demo.registration.period_id);
        let exam_period_id = demo.exam_periods.first().map(|p| p.id).unwrap_or(0);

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
        self.error_banner.set(None);
        self.toast_message
            .set(Some("Đang chạy chế độ Demo (dữ liệu mẫu TLU)".to_string()));
    }

    pub fn logout(mut self) {
        let _ = storage::clear_session();
        self.is_authenticated.set(false);
        self.is_demo_mode.set(false);
        self.user.set(None);
        self.client.set(TluClient::default());
        self.semesters.set(Vec::new());
        self.courses.set(Vec::new());
        self.exam_periods.set(Vec::new());
        self.exam_rooms.set(Vec::new());
        self.tuition.set(None);
        self.grades.set(Vec::new());
        self.education_program.set(None);
        self.registration.set(None);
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
                    let _ = storage::save_session(&SavedSession {
                        base_url,
                        token,
                        user: profile.clone(),
                    });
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

    pub async fn refresh_all(mut self) {
        if *self.is_demo_mode.read() {
            self.load_demo();
            return;
        }
        self.loading.set(true);
        self.error_banner.set(None);

        let cli = self.client.read().clone();

        // 1. Semesters & Course hours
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

            // Schedule
            match cli.get_schedule(sem_id).await {
                Ok(list) => self.courses.set(list),
                Err(e) => self.error_banner.set(Some(e.to_string())),
            }

            // Exams
            self.load_exams_for_semester(sem_id).await;

            // Registration period
            if let Some(period) = sem.register_periods.first() {
                self.selected_reg_period_id.set(period.id);
                self.load_registration_for_period(period.id).await;
            }
        }

        // Tuition
        if let Ok(t) = cli.get_tuition().await {
            self.tuition.set(Some(t));
        }

        // Grades & Education Program Progress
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
                let first_id = periods.first().map(|p| p.id).unwrap_or(0);
                self.exam_periods.set(periods);
                self.selected_exam_period_id.set(first_id);
                if first_id != 0 {
                    let round = *self.selected_exam_round.read();
                    if let Ok(rooms) = cli.get_exam_rooms(semester_id, first_id, round).await {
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
            Ok(data) => self.registration.set(Some(data)),
            Err(e) => {
                self.registration.set(None);
                self.error_banner.set(Some(e.to_string()));
            }
        }
        self.loading.set(false);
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

        let raw_json = self
            .registration
            .read()
            .as_ref()
            .and_then(|d| {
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
            cli.register_course(person_id, period_id, &payload).await
        };

        match res {
            Ok(action) => {
                self.toast_message.set(Some(action.message));
                // Refresh registration list and schedule immediately
                self.load_registration_for_period(period_id).await;
            }
            Err(e) => {
                self.error_banner.set(Some(e.to_string()));
            }
        }
        self.loading.set(false);
    }
}
