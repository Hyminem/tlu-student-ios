use std::collections::HashMap;

use chrono::{Datelike, Duration, FixedOffset, NaiveDate, TimeZone, Utc};

use crate::models::{CourseHour, EnrolledCourse, RegistrationClass, Semester, TimetableSlot};

/// Vietnam timezone (UTC+7).
pub fn vietnam_offset() -> FixedOffset {
    FixedOffset::east_opt(7 * 3600).expect("valid UTC+7 offset")
}

/// Convert epoch milliseconds into Vietnam local date (`NaiveDate`).
pub fn epoch_ms_to_vn_date(ms: i64) -> Option<NaiveDate> {
    if ms <= 0 {
        return None;
    }
    let dt = Utc.timestamp_millis_opt(ms).single()?;
    Some(dt.with_timezone(&vietnam_offset()).date_naive())
}

/// Format epoch milliseconds as `dd/MM/yyyy` in Vietnam timezone.
pub fn format_vn_date(ms: i64) -> String {
    match epoch_ms_to_vn_date(ms) {
        Some(d) => d.format("%d/%m/%Y").to_string(),
        None => "—".to_string(),
    }
}

/// Today's date in Vietnam timezone.
pub fn today_vn() -> NaiveDate {
    Utc::now().with_timezone(&vietnam_offset()).date_naive()
}

/// Convert `chrono::Weekday` to TLU `weekIndex` (2 = Mon .. 8 = Sun).
pub fn weekday_to_tlu_day(date: NaiveDate) -> u8 {
    match date.weekday() {
        chrono::Weekday::Mon => 2,
        chrono::Weekday::Tue => 3,
        chrono::Weekday::Wed => 4,
        chrono::Weekday::Thu => 5,
        chrono::Weekday::Fri => 6,
        chrono::Weekday::Sat => 7,
        chrono::Weekday::Sun => 8,
    }
}

/// Compute the academic week number (1-based) of `target_date` within a semester.
/// Falls back to week 1 if `semester.start_date` is missing or in the future.
pub fn academic_week_for_date(semester: &Semester, target_date: NaiveDate) -> u8 {
    let Some(start) = epoch_ms_to_vn_date(semester.start_date) else {
        return 1;
    };
    // Align semester start to Monday of its week.
    let days_from_mon = start.weekday().num_days_from_monday() as i64;
    let week1_monday = start - Duration::days(days_from_mon);
    let diff = (target_date - week1_monday).num_days();
    if diff < 0 {
        1
    } else {
        ((diff / 7) + 1).clamp(1, 30) as u8
    }
}

/// Compute the Monday..Sunday date range for a given 1-based academic week.
pub fn week_date_range(semester: &Semester, week: u8) -> Option<(NaiveDate, NaiveDate)> {
    let start = epoch_ms_to_vn_date(semester.start_date)?;
    let days_from_mon = start.weekday().num_days_from_monday() as i64;
    let week1_monday = start - Duration::days(days_from_mon);
    let monday = week1_monday + Duration::days((week.saturating_sub(1) as i64) * 7);
    let sunday = monday + Duration::days(6);
    Some((monday, sunday))
}

/// Total number of weeks spanned by a list of courses (minimum 15).
pub fn max_semester_week(courses: &[EnrolledCourse]) -> u8 {
    courses
        .iter()
        .flat_map(|c| c.timetables.iter())
        .map(|t| t.to_week)
        .max()
        .unwrap_or(15)
        .max(1)
}

/// Resolved class session ready to render in either "Hôm nay" or "Lưới tuần".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleSession {
    pub course_id: i64,
    pub subject_code: String,
    pub subject_name: String,
    pub class_code: String,
    pub credits: u8,
    pub day_of_week: u8,
    pub start_period: u8,
    pub end_period: u8,
    pub start_time: String,
    pub end_time: String,
    pub room: String,
    pub lecturer: String,
    pub from_week: u8,
    pub to_week: u8,
    /// Color index (0..8) deterministically assigned by subject code.
    pub color_index: usize,
}

impl ScheduleSession {
    pub fn period_span(&self) -> u8 {
        self.end_period.saturating_sub(self.start_period) + 1
    }
}

/// Build a lookup map from period index/id -> `CourseHour`.
pub fn build_hour_map(hours: &[CourseHour]) -> HashMap<u8, CourseHour> {
    let source = if hours.is_empty() {
        CourseHour::default_tlu_hours()
    } else {
        hours.to_vec()
    };
    let mut map = HashMap::new();
    for h in source {
        map.insert(h.index_number, h);
    }
    map
}

fn resolve_time_range(slot: &TimetableSlot, hours: &HashMap<u8, CourseHour>) -> (String, String) {
    let start = hours
        .get(&slot.start_hour)
        .map(|h| h.start_string.clone())
        .unwrap_or_else(|| format!("T{}", slot.start_hour));
    let end = hours
        .get(&slot.end_hour)
        .map(|h| h.end_string.clone())
        .unwrap_or_else(|| format!("T{}", slot.end_hour));
    (start, end)
}

fn subject_color_index(code: &str, name: &str) -> usize {
    let key = if !code.is_empty() { code } else { name };
    let hash: usize = key
        .bytes()
        .fold(17usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    hash % 8
}

fn slot_active_in_week(slot: &TimetableSlot, week: u8) -> bool {
    if slot.from_week == 0 && slot.to_week == 0 {
        return true;
    }
    let from = if slot.from_week == 0 { 1 } else { slot.from_week };
    let to = if slot.to_week == 0 { 52 } else { slot.to_week };
    week >= from && week <= to
}

/// Build all scheduled class sessions for a specific academic week (sorted by day & period).
pub fn sessions_for_week(
    courses: &[EnrolledCourse],
    hours: &[CourseHour],
    week: u8,
) -> Vec<ScheduleSession> {
    let hour_map = build_hour_map(hours);
    let mut out = Vec::new();

    for course in courses {
        let color_index = subject_color_index(&course.subject_code, &course.subject_name);
        for slot in &course.timetables {
            if !slot_active_in_week(slot, week) {
                continue;
            }
            let (start_time, end_time) = resolve_time_range(slot, &hour_map);
            let lecturer = if !slot.teacher_name.is_empty() {
                slot.teacher_name.clone()
            } else {
                course.lecturer_name.clone()
            };
            out.push(ScheduleSession {
                course_id: course.id,
                subject_code: course.subject_code.clone(),
                subject_name: course.subject_name.clone(),
                class_code: course.class_code.clone(),
                credits: course.credits,
                day_of_week: slot.day_of_week,
                start_period: slot.start_hour.max(1),
                end_period: slot.end_hour.max(slot.start_hour.max(1)),
                start_time,
                end_time,
                room: slot.full_room(),
                lecturer,
                from_week: slot.from_week,
                to_week: slot.to_week,
                color_index,
            });
        }
    }

    out.sort_by_key(|s| (s.day_of_week, s.start_period, s.end_period));
    out
}

/// Build the list of classes for a specific calendar date ("Lịch học hôm nay").
pub fn sessions_for_date(
    courses: &[EnrolledCourse],
    hours: &[CourseHour],
    semester: &Semester,
    date: NaiveDate,
) -> Vec<ScheduleSession> {
    let week = academic_week_for_date(semester, date);
    let day = weekday_to_tlu_day(date);
    sessions_for_week(courses, hours, week)
        .into_iter()
        .filter(|s| s.day_of_week == day)
        .collect()
}

/// Convert registration class sections (pinned / registered during course registration) into
/// renderable timetable sessions.
///
/// - `week = Some(w)`: only slots active in academic week `w`.
/// - `week = None`: every distinct weekly slot (day + periods) across the whole semester,
///   used for the "TKB tuần dự kiến" preview in the registration tab.
pub fn sessions_for_registration_classes(
    classes: &[RegistrationClass],
    hours: &[CourseHour],
    week: Option<u8>,
) -> Vec<ScheduleSession> {
    let hour_map = build_hour_map(hours);
    let mut out: Vec<ScheduleSession> = Vec::new();

    for class in classes {
        let color_index = subject_color_index("", &class.subject_name);
        let class_code = if !class.display_code.is_empty() {
            class.display_code.clone()
        } else {
            class.code.clone()
        };
        for slot in &class.timetables {
            if let Some(w) = week {
                if !slot_active_in_week(slot, w) {
                    continue;
                }
            }
            let start_period = slot.start_hour.max(1);
            let end_period = slot.end_hour.max(start_period);
            if out.iter().any(|s| {
                s.course_id == class.id
                    && s.day_of_week == slot.day_of_week
                    && s.start_period == start_period
                    && s.end_period == end_period
            }) {
                // Same weekly slot split across multiple week ranges: merge the week span.
                if let Some(existing) = out.iter_mut().find(|s| {
                    s.course_id == class.id
                        && s.day_of_week == slot.day_of_week
                        && s.start_period == start_period
                }) {
                    existing.from_week = existing.from_week.min(slot.from_week);
                    existing.to_week = existing.to_week.max(slot.to_week);
                }
                continue;
            }
            let (start_time, end_time) = resolve_time_range(slot, &hour_map);
            out.push(ScheduleSession {
                course_id: class.id,
                subject_code: String::new(),
                subject_name: class.subject_name.clone(),
                class_code: class_code.clone(),
                credits: class.credits,
                day_of_week: slot.day_of_week,
                start_period,
                end_period,
                start_time,
                end_time,
                room: slot.full_room(),
                lecturer: slot.teacher_name.clone(),
                from_week: slot.from_week,
                to_week: slot.to_week,
                color_index,
            });
        }
    }

    out.sort_by_key(|s| (s.day_of_week, s.start_period, s.end_period));
    out
}

/// Teaching phase of a class within the semester (TLU chia mỗi học kỳ thành 2 giai đoạn).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudyPhase {
    /// Giai đoạn 1: toàn bộ buổi học nằm ở nửa đầu học kỳ.
    Phase1,
    /// Giai đoạn 2: toàn bộ buổi học nằm ở nửa sau học kỳ.
    Phase2,
    /// Học xuyên suốt cả 2 giai đoạn.
    FullSemester,
}

impl StudyPhase {
    pub fn label(self) -> &'static str {
        match self {
            StudyPhase::Phase1 => "Giai đoạn 1",
            StudyPhase::Phase2 => "Giai đoạn 2",
            StudyPhase::FullSemester => "Cả kỳ",
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            StudyPhase::Phase1 => "ph-1",
            StudyPhase::Phase2 => "ph-2",
            StudyPhase::FullSemester => "ph-all",
        }
    }
}

/// Last week of giai đoạn 1, derived from the longest week span (e.g. 16 tuần → GĐ1 = tuần 1–8).
pub fn phase_split_week(sessions: &[ScheduleSession]) -> u8 {
    let max_week = sessions
        .iter()
        .map(|s| if s.to_week == 0 { 0 } else { s.to_week })
        .max()
        .unwrap_or(0);
    if max_week < 2 {
        return 0;
    }
    max_week.div_ceil(2)
}

/// Classify a session into giai đoạn 1 / giai đoạn 2 / cả kỳ given the split week.
pub fn session_phase(session: &ScheduleSession, split_week: u8) -> StudyPhase {
    if split_week == 0 || (session.from_week == 0 && session.to_week == 0) {
        return StudyPhase::FullSemester;
    }
    let from = session.from_week.max(1);
    let to = if session.to_week == 0 { u8::MAX } else { session.to_week };
    if to <= split_week {
        StudyPhase::Phase1
    } else if from > split_week {
        StudyPhase::Phase2
    } else {
        StudyPhase::FullSemester
    }
}

/// Compute the giai đoạn 1 / giai đoạn 2 split week across all open classes in a registration period.
pub fn registration_split_week(
    data: Option<&crate::models::RegistrationPeriodData>,
    pinned: &[RegistrationClass],
    fallback_max_week: u8,
) -> u8 {
    let reg_max = data
        .map(|d| {
            d.subjects
                .iter()
                .flat_map(|s| s.classes.iter())
                .flat_map(|c| c.timetables.iter())
                .map(|t| t.to_week)
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    let pin_max = pinned
        .iter()
        .flat_map(|c| c.timetables.iter())
        .map(|t| t.to_week)
        .max()
        .unwrap_or(0);
    let max_w = reg_max.max(pin_max).max(fallback_max_week);
    if max_w < 2 {
        8
    } else {
        max_w.div_ceil(2)
    }
}

/// Classify a registration class section into Phase 1, Phase 2, or FullSemester.
pub fn class_phase(class: &RegistrationClass, split_week: u8) -> StudyPhase {
    if split_week == 0 || class.timetables.is_empty() {
        return StudyPhase::FullSemester;
    }
    let mut has_phase1 = false;
    let mut has_phase2 = false;
    for slot in &class.timetables {
        if slot.from_week == 0 && slot.to_week == 0 {
            return StudyPhase::FullSemester;
        }
        let from = slot.from_week.max(1);
        let to = if slot.to_week == 0 { u8::MAX } else { slot.to_week };
        if to <= split_week {
            has_phase1 = true;
        } else if from > split_week {
            has_phase2 = true;
        } else {
            return StudyPhase::FullSemester;
        }
    }
    match (has_phase1, has_phase2) {
        (true, false) => StudyPhase::Phase1,
        (false, true) => StudyPhase::Phase2,
        _ => StudyPhase::FullSemester,
    }
}
