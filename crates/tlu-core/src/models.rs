use serde::{Deserialize, Serialize};
use serde_json::Value;

/// OAuth2 token returned by `POST /education/oauth/token`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AuthToken {
    pub access_token: String,
    #[serde(default = "default_token_type")]
    pub token_type: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: i64,
    #[serde(default)]
    pub scope: Option<String>,
    /// Raw JSON body from `/education/oauth/token`, URL-encoded as `Cookie: token=...`
    /// because some TLU endpoints (exam rooms, registration) require that cookie.
    #[serde(default)]
    pub raw_json: String,
}

fn default_token_type() -> String {
    "Cookie".to_string()
}

/// Login CAPTCHA + anti-forgery challenge fetched from `sv.tlu.edu.vn/sinh-vien-dang-nhap.html`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct LoginChallenge {
    /// Base64 data URI (`data:image/png;base64,...`) rendered directly in the login UI.
    pub captcha_data_uri: String,
    /// Hidden `__RequestVerificationToken` required by ASP.NET MVC login POST.
    pub verification_token: String,
}

/// Logged-in TLU student profile from `/education/api/users/getCurrentUser`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StudentUser {
    /// `person.id` used as `{personId}` in course registration endpoints.
    pub person_id: i64,
    /// Student ID / username (e.g. `2251172345`).
    pub student_code: String,
    pub full_name: String,
    #[serde(default)]
    pub class_name: String,
    pub email: String,
}

/// Time slot definition for a single teaching period (Tiết 1..15).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CourseHour {
    pub id: i64,
    pub index_number: u8,
    pub name: String,
    pub start_string: String,
    pub end_string: String,
}

impl CourseHour {
    /// Standard TLU period schedule used as a fallback if `/coursehour/1/1000` is partial.
    pub fn default_tlu_hours() -> Vec<Self> {
        let slots = [
            (1, "07:00", "07:50"),
            (2, "07:55", "08:45"),
            (3, "08:50", "09:40"),
            (4, "09:45", "10:35"),
            (5, "10:40", "11:30"),
            (6, "11:35", "12:25"),
            (7, "12:55", "13:45"),
            (8, "13:50", "14:40"),
            (9, "14:45", "15:35"),
            (10, "15:40", "16:30"),
            (11, "16:35", "17:25"),
            (12, "17:30", "18:20"),
            (13, "18:50", "19:40"),
            (14, "19:45", "20:35"),
            (15, "20:40", "21:30"),
        ];
        slots
            .into_iter()
            .map(|(idx, start, end)| Self {
                id: idx as i64,
                index_number: idx,
                name: format!("Tiết {idx}"),
                start_string: start.to_string(),
                end_string: end.to_string(),
            })
            .collect()
    }
}

/// Registration period attached to a semester.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegisterPeriod {
    pub id: i64,
    pub name: String,
    pub start_register_time: i64,
    pub end_register_time: i64,
    pub end_unregister_time: i64,
    pub start_register_time_string: String,
    pub end_register_time_string: String,
    pub end_unregister_time_string: String,
}

/// Academic semester metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Semester {
    pub id: i64,
    pub semester_code: String,
    pub semester_name: String,
    /// Epoch milliseconds.
    pub start_date: i64,
    /// Epoch milliseconds.
    pub end_date: i64,
    pub is_current: bool,
    pub ordinal_numbers: i32,
    pub register_periods: Vec<RegisterPeriod>,
}

/// Academic school year containing semesters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SchoolYear {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub year: i32,
    pub current: bool,
    pub semesters: Vec<Semester>,
}

/// Single recurring weekly class slot inside a course timetable.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TimetableSlot {
    pub id: i64,
    /// TLU `weekIndex`: 2 = Thứ 2, 3 = Thứ 3, ..., 7 = Thứ 7, 8 = Chủ nhật.
    pub day_of_week: u8,
    pub from_week: u8,
    pub to_week: u8,
    pub start_date: i64,
    pub end_date: i64,
    /// Starting period index (1..=15).
    pub start_hour: u8,
    /// Ending period index (1..=15).
    pub end_hour: u8,
    pub start_hour_id: i64,
    pub end_hour_id: i64,
    pub room_name: String,
    pub building_name: String,
    pub teacher_name: String,
}

impl TimetableSlot {
    pub fn day_label(&self) -> &'static str {
        day_of_week_label(self.day_of_week)
    }

    pub fn short_day_label(&self) -> &'static str {
        day_of_week_short(self.day_of_week)
    }

    pub fn full_room(&self) -> String {
        if !self.building_name.is_empty() && !self.room_name.contains(&self.building_name) {
            format!("{} ({})", self.room_name, self.building_name)
        } else if !self.room_name.is_empty() {
            self.room_name.clone()
        } else {
            "Chưa xếp phòng".to_string()
        }
    }
}

pub fn day_of_week_label(day: u8) -> &'static str {
    match day {
        2 => "Thứ 2",
        3 => "Thứ 3",
        4 => "Thứ 4",
        5 => "Thứ 5",
        6 => "Thứ 6",
        7 => "Thứ 7",
        8 => "Chủ nhật",
        _ => "Không rõ",
    }
}

pub fn day_of_week_short(day: u8) -> &'static str {
    match day {
        2 => "T2",
        3 => "T3",
        4 => "T4",
        5 => "T5",
        6 => "T6",
        7 => "T7",
        8 => "CN",
        _ => "?",
    }
}

/// Enrolled course from `/education/api/StudentCourseSubject/studentLoginUser/{semesterId}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EnrolledCourse {
    pub id: i64,
    pub subject_name: String,
    pub subject_code: String,
    pub credits: u8,
    pub class_code: String,
    pub class_name: String,
    pub lecturer_name: String,
    pub lecturer_email: String,
    pub status: String,
    pub timetables: Vec<TimetableSlot>,
}

/// Exam period from `/education/api/registerperiod/find/{semesterId}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExamPeriod {
    pub id: i64,
    pub exam_period_code: String,
    pub name: String,
    pub start_date: i64,
    pub end_date: i64,
    pub number_of_exam_days: i32,
}

/// Exam room assignment from `/education/api/semestersubjectexamroom/getListRoomByStudentByLoginUser/{sem}/{period}/{round}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExamRoom {
    pub id: i64,
    pub subject_name: String,
    pub exam_period_code: String,
    /// Số báo danh (SBD).
    pub exam_code: String,
    pub student_code: String,
    /// Epoch milliseconds for the exam day.
    pub exam_date: i64,
    pub start_hour_string: String,
    pub room_code: String,
    pub room_name: String,
    pub building_name: String,
    pub exam_method: String,
    pub notes: String,
    pub expected_students: i32,
    pub round: u8,
}

/// Line item inside a tuition fee invoice.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TuitionDetail {
    pub fee_name: String,
    pub amount: f64,
    pub total_amount: f64,
    pub note: String,
}

/// Tuition record for a semester / registration period.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TuitionItem {
    pub id: i64,
    pub semester_name: String,
    pub period_name: String,
    pub amount: f64,
    pub amount_paid: f64,
    pub note: String,
    pub is_complete: bool,
    pub is_pending: bool,
    pub details: Vec<TuitionDetail>,
}

impl TuitionItem {
    pub fn remaining(&self) -> f64 {
        (self.amount - self.amount_paid).max(0.0)
    }
}

/// Full tuition payable overview from `/education/api/student/viewstudentpayablebyLoginUser`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TuitionSummary {
    pub total_payable: f64,
    pub total_paid: f64,
    pub remaining_amount: f64,
    pub items: Vec<TuitionItem>,
}

/// Single course grade entry from `/education/api/studentsubjectmark/getListStudentMarkBySemesterByLoginUser/0`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StudentMark {
    pub subject_code: String,
    pub subject_name: String,
    pub credits: u8,
    /// Final 10-point score (`mark`).
    pub mark: Option<f64>,
    /// Process score (`markQT`).
    pub mark_qt: Option<f64>,
    /// Final exam score (`markTHI`).
    pub mark_thi: Option<f64>,
    /// Letter grade (`charMark`: A, B+, B, C+, C, D+, D, F).
    pub char_mark: String,
    pub study_time: i32,
    pub exam_round: i32,
    pub is_calculate_mark: bool,
    pub semester_id: i64,
    pub semester_code: String,
    pub semester_name: String,
}

/// Class section available for registration inside `CourseRegisterViewObject`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RegistrationClass {
    pub id: i64,
    pub code: String,
    pub display_code: String,
    pub subject_id: i64,
    pub subject_name: String,
    pub credits: u8,
    pub max_student: i32,
    pub number_student: i32,
    pub is_selected: bool,
    pub is_full: bool,
    /// Overlap flag reported by TLU server (`isOvelapTime`).
    pub is_overlap_server: bool,
    pub status: String,
    pub timetables: Vec<TimetableSlot>,
    /// Exact original JSON object returned by `findByPeriod`, required verbatim
    /// as the request body for `add-register` and `remove-register`.
    pub raw_json: Value,
}

impl RegistrationClass {
    pub fn remaining_slots(&self) -> i32 {
        (self.max_student - self.number_student).max(0)
    }
}

/// Subject group containing selectable class sections during registration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SubjectRegistrationGroup {
    #[serde(default)]
    pub subject_code: String,
    pub subject_name: String,
    pub credits: u8,
    #[serde(default)]
    pub ds_hoc_phan_duoc_hoc: String,
    #[serde(default)]
    pub ma_mon_cha: String,
    #[serde(default)]
    pub classes_loaded: bool,
    pub classes: Vec<RegistrationClass>,
}

/// Complete payload returned by `findByPeriod`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RegistrationPeriodData {
    pub period_id: i64,
    pub start_date: Option<i64>,
    pub end_date: Option<i64>,
    pub subjects: Vec<SubjectRegistrationGroup>,
}

/// Result returned by `add-register` or `remove-register`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegistrationActionResult {
    pub status: i32,
    pub message: String,
    pub success: bool,
}

/// Persisted login session stored locally on the device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SavedSession {
    pub base_url: String,
    pub token: AuthToken,
    pub user: StudentUser,
}

/// Student enrollment & education program metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ProgramInfo {
    pub program_id: i64,
    pub program_name: String,
    pub class_code: String,
    pub speciality_name: String,
    pub department_name: String,
    pub course_year: String,
}

/// A single subject inside an education program knowledge block.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProgramSubjectItem {
    pub id: i64,
    pub subject_code: String,
    pub subject_name: String,
    pub credits: u8,
    pub has_mark: bool,
    pub passed: bool,
    pub char_mark: String,
    pub mark_4: Option<f64>,
    pub block_type: i32,
    pub is_counted_in_gpa: bool,
}

/// Recursive knowledge block in the TLU education program tree.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EducationBlock {
    pub id: i64,
    pub block_type: i32,
    pub display_name: String,
    pub passed_credits: u32,
    pub total_credits: u32,
    pub min_credits: u32,
    pub is_complete: bool,
    /// True for conditional/non-GPA blocks (GDTC, GDQP, Chuẩn đầu ra, Môn học điều kiện).
    pub is_excluded_from_gpa: bool,
    pub subjects: Vec<ProgramSubjectItem>,
    pub children: Vec<EducationBlock>,
}

/// Aggregated curriculum completion summary for a student.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EducationProgramProgress {
    pub program_info: ProgramInfo,
    pub blocks: Vec<EducationBlock>,
    pub total_required_credits: u32,
    pub total_passed_credits: u32,
    pub remaining_credits: u32,
    /// Remaining unstudied credits that count toward cumulative GPA (excluding GDTC/GDQP/conditional).
    pub remaining_gpa_credits: u32,
    pub completion_percent: f64,
    pub completed_subjects_count: usize,
    pub incomplete_subjects_count: usize,
}

