#[cfg(target_os = "ios")]
use std::ffi::CString;

use chrono::{DateTime, Duration, FixedOffset, NaiveTime, TimeZone, Utc};

use crate::models::{CourseHour, EnrolledCourse, ExamRoom, Semester};
use crate::schedule::{
    academic_week_for_date, build_hour_map, epoch_ms_to_vn_date, sessions_for_week, vietnam_offset,
    weekday_to_tlu_day,
};

/// Maximum local notifications to register with iOS (Apple's system cap is 64).
pub const MAX_IOS_NOTIFICATIONS: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReminderKind {
    /// Exam reminder scheduled 3 days before exam date/time.
    ExamThreeDaysBefore,
    /// Class reminder scheduled 30 minutes before class start time.
    ClassThirtyMinutesBefore,
}

/// A concrete scheduled reminder ready to display in UI and register with iOS `UNUserNotificationCenter`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledReminder {
    pub id: String,
    pub kind: ReminderKind,
    pub title: String,
    pub body: String,
    /// Exact UTC epoch seconds when the notification should fire.
    pub fire_at_secs: i64,
    /// Human-readable Vietnam local fire timestamp (`HH:mm dd/MM`).
    pub fire_label: String,
}

/// Parse `"HH:MM"` or `"H:MM"` string into `NaiveTime`.
fn parse_hh_mm(s: &str) -> Option<NaiveTime> {
    let trimmed = s.trim();
    // Handle strings like "07:30", "7:30", or "07:30 - 09:00"
    let first_token = trimmed
        .split(|c: char| c.is_whitespace() || c == '-' || c == '–')
        .find(|t| t.contains(':'))?;
    let mut parts = first_token.split(':');
    let h: u32 = parts.next()?.trim().parse().ok()?;
    let m: u32 = parts.next()?.trim().parse().ok()?;
    NaiveTime::from_hms_opt(h, m, 0)
}

fn vn_datetime_to_secs(
    offset: FixedOffset,
    date: chrono::NaiveDate,
    time: NaiveTime,
) -> Option<DateTime<FixedOffset>> {
    offset.from_local_datetime(&date.and_time(time)).single()
}

/// Build all upcoming local notifications:
/// - **Lịch thi**: 3 ngày trước giờ thi (ưu tiên cao nhất)
/// - **Lịch học**: 30 phút trước giờ vào lớp trong 14 ngày tới
/// Sorted chronologically and capped at `MAX_IOS_NOTIFICATIONS` (60) for iOS.
pub fn build_upcoming_reminders(
    now_utc: DateTime<Utc>,
    semester: Option<&Semester>,
    courses: &[EnrolledCourse],
    hours: &[CourseHour],
    exam_rooms: &[ExamRoom],
) -> Vec<ScheduledReminder> {
    let offset = vietnam_offset();
    let now_vn = now_utc.with_timezone(&offset);
    let now_secs = now_utc.timestamp();

    // 1. Exam reminders: 3 days before exam
    let mut exam_reminders = Vec::new();
    for exam in exam_rooms {
        let Some(exam_date) = epoch_ms_to_vn_date(exam.exam_date) else {
            continue;
        };
        let exam_time = parse_hh_mm(&exam.start_hour_string)
            .unwrap_or_else(|| NaiveTime::from_hms_opt(8, 0, 0).expect("valid 08:00"));
        let Some(exam_dt) = vn_datetime_to_secs(offset, exam_date, exam_time) else {
            continue;
        };
        let fire_dt = exam_dt - Duration::days(3);
        let fire_secs = fire_dt.timestamp();
        if fire_secs <= now_secs + 10 {
            continue;
        }

        let mut room = if !exam.room_name.is_empty() {
            exam.room_name.clone()
        } else if !exam.room_code.is_empty() {
            exam.room_code.clone()
        } else {
            "(chưa xếp phòng)".to_string()
        };
        if !exam.building_name.is_empty() && !room.contains(&exam.building_name) {
            room = format!("{} – {}", room, exam.building_name);
        }
        let sbd_part = if !exam.exam_code.is_empty() {
            format!(", SBD {}", exam.exam_code)
        } else {
            String::new()
        };
        let weekday = crate::models::day_of_week_label(weekday_to_tlu_day(exam_date));

        exam_reminders.push(ScheduledReminder {
            id: format!("tlu_exam_{}_{}", exam.id, exam.exam_date),
            kind: ReminderKind::ExamThreeDaysBefore,
            title: format!("Lịch thi: {}", exam.subject_name),
            body: format!(
                "Bạn sẽ thi môn {} lúc {} {}, ngày {} tại phòng {}{}.",
                exam.subject_name,
                exam_time.format("%H:%M"),
                weekday,
                exam_date.format("%d/%m/%Y"),
                room,
                sbd_part
            ),
            fire_at_secs: fire_secs,
            fire_label: fire_dt.format("%H:%M %d/%m").to_string(),
        });
    }
    exam_reminders.sort_by_key(|r| r.fire_at_secs);

    // 2. Class reminders: 30 minutes before each class over the next 14 days
    let mut class_reminders = Vec::new();
    if let Some(sem) = semester {
        let _hour_map = build_hour_map(hours);
        let start_day = now_vn.date_naive();
        for day_offset in 0..14i64 {
            let date = start_day + Duration::days(day_offset);
            let week = academic_week_for_date(sem, date);
            let tlu_day = weekday_to_tlu_day(date);
            let sessions = sessions_for_week(courses, hours, week);

            for s in sessions.into_iter().filter(|s| s.day_of_week == tlu_day) {
                let Some(start_t) = parse_hh_mm(&s.start_time) else {
                    continue;
                };
                let Some(class_dt) = vn_datetime_to_secs(offset, date, start_t) else {
                    continue;
                };
                let fire_dt = class_dt - Duration::minutes(30);
                let fire_secs = fire_dt.timestamp();
                if fire_secs <= now_secs + 10 {
                    continue;
                }

                class_reminders.push(ScheduledReminder {
                    id: format!(
                        "tlu_class_{}_{}_{}",
                        s.course_id,
                        date.format("%Y%m%d"),
                        s.start_period
                    ),
                    kind: ReminderKind::ClassThirtyMinutesBefore,
                    title: format!("Sắp vào học: {}", s.subject_name),
                    body: format!(
                        "30 phút nữa bạn sẽ học môn {} tại phòng {} ({}–{}, tiết {}–{}).",
                        s.subject_name,
                        s.room,
                        s.start_time,
                        s.end_time,
                        s.start_period,
                        s.end_period
                    ),
                    fire_at_secs: fire_secs,
                    fire_label: fire_dt.format("%H:%M %d/%m").to_string(),
                });
            }
        }
    }
    class_reminders.sort_by_key(|r| r.fire_at_secs);

    // Prioritize all exam reminders first, then fill remaining slots up to MAX_IOS_NOTIFICATIONS
    let mut combined = Vec::with_capacity(MAX_IOS_NOTIFICATIONS);
    for r in exam_reminders.into_iter().take(MAX_IOS_NOTIFICATIONS) {
        combined.push(r);
    }
    let remaining_slots = MAX_IOS_NOTIFICATIONS.saturating_sub(combined.len());
    for r in class_reminders.into_iter().take(remaining_slots) {
        combined.push(r);
    }
    combined.sort_by_key(|r| r.fire_at_secs);
    combined
}

#[cfg(target_os = "ios")]
extern "C" {
    fn tlu_ios_request_notification_permission();
    fn tlu_ios_clear_scheduled_notifications();
    fn tlu_ios_schedule_notification(
        identifier: *const std::os::raw::c_char,
        title: *const std::os::raw::c_char,
        body: *const std::os::raw::c_char,
        trigger_epoch_secs: f64,
    );
}

/// Request iOS local notification permission (`UNUserNotificationCenter`).
pub fn request_ios_notification_permission() {
    #[cfg(target_os = "ios")]
    unsafe {
        tlu_ios_request_notification_permission();
    }
}

/// Replace all pending iOS local notifications with the latest computed schedule & exam reminders.
/// Returns the number of reminders synced.
pub fn sync_ios_notifications(reminders: &[ScheduledReminder]) -> usize {
    #[cfg(target_os = "ios")]
    {
        unsafe {
            tlu_ios_clear_scheduled_notifications();
        }
        let mut scheduled = 0usize;
        for r in reminders.iter().take(MAX_IOS_NOTIFICATIONS) {
            if let (Ok(id), Ok(title), Ok(body)) = (
                CString::new(r.id.as_str()),
                CString::new(r.title.as_str()),
                CString::new(r.body.as_str()),
            ) {
                unsafe {
                    tlu_ios_schedule_notification(
                        id.as_ptr(),
                        title.as_ptr(),
                        body.as_ptr(),
                        r.fire_at_secs as f64,
                    );
                }
                scheduled += 1;
            }
        }
        scheduled
    }

    #[cfg(not(target_os = "ios"))]
    {
        reminders.len().min(MAX_IOS_NOTIFICATIONS)
    }
}

/// Schedule a one-off immediate test notification firing in 5 seconds (for verifying iOS permissions).
pub fn schedule_test_notification_in_5s() {
    let fire_secs = Utc::now().timestamp() + 5;
    #[cfg(target_os = "ios")]
    {
        if let (Ok(id), Ok(title), Ok(body)) = (
            CString::new("tlu_test_ping"),
            CString::new("TLU Student • Thông báo hoạt động"),
            CString::new("Thông báo đã hoạt động: lịch thi báo trước 3 ngày (giờ, ngày, phòng thi), lịch học báo trước 30 phút (môn & phòng học)."),
        ) {
            unsafe {
                tlu_ios_request_notification_permission();
                tlu_ios_schedule_notification(
                    id.as_ptr(),
                    title.as_ptr(),
                    body.as_ptr(),
                    fire_secs as f64,
                );
            }
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = fire_secs;
    }
}
