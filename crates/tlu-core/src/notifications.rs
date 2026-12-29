#[cfg(target_os = "ios")]
use std::ffi::CString;

use chrono::{DateTime, Duration, FixedOffset, NaiveTime, TimeZone, Utc};

use crate::models::{day_of_week_label, CourseHour, EnrolledCourse, ExamRoom, Semester};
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
    /// Class reminder scheduled 30 minutes before class start time (today & tomorrow only).
    ClassThirtyMinutesBefore,
}

/// A concrete scheduled reminder ready to display in UI (with realtime countdown)
/// and register with iOS `UNUserNotificationCenter`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledReminder {
    pub id: String,
    pub kind: ReminderKind,
    /// Title delivered to the iOS notification banner when it fires.
    pub title: String,
    /// Body delivered to the iOS notification banner when it fires.
    pub body: String,
    pub subject_name: String,
    pub room: String,
    /// Class/exam time slot label (e.g., `"07:00–09:35"` or `"07:30"`).
    pub time_label: String,
    /// Optional extra tag (e.g., `"SBD 042"` for exams).
    pub extra_note: String,
    /// Exact UTC epoch seconds when the class or exam actually starts (for realtime countdown).
    pub event_at_secs: i64,
    /// Exact UTC epoch seconds when the iOS notification should fire.
    pub fire_at_secs: i64,
    /// Human-readable Vietnam local fire timestamp (`HH:mm dd/MM`).
    pub fire_label: String,
}

/// Parse `"HH:MM"` or `"H:MM"` string into `NaiveTime`.
fn parse_hh_mm(s: &str) -> Option<NaiveTime> {
    let trimmed = s.trim();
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

/// Format a live realtime countdown from `now_utc` until `event_at_secs`.
pub fn format_countdown_vn(now_utc: DateTime<Utc>, event_at_secs: i64) -> String {
    let diff = event_at_secs - now_utc.timestamp();
    if diff <= 0 {
        return "Đang diễn ra".to_string();
    }
    let total_mins = (diff + 59) / 60;
    if total_mins < 60 {
        return format!("Còn {total_mins} phút");
    }
    let total_hours = total_mins / 60;
    let rem_mins = total_mins % 60;
    if total_hours < 24 {
        if rem_mins == 0 {
            return format!("Còn {total_hours} giờ");
        }
        return format!("Còn {total_hours} giờ {rem_mins} phút");
    }
    let days = total_hours / 24;
    let rem_hours = total_hours % 24;
    if rem_hours == 0 {
        format!("Còn {days} ngày")
    } else {
        format!("Còn {days} ngày {rem_hours} giờ")
    }
}

/// Format a realtime summary line and countdown badge for displaying a reminder in-app
/// (so each upcoming class/exam shows live time remaining instead of static `"30 phút nữa"` text).
pub fn format_reminder_display(r: &ScheduledReminder, now_utc: DateTime<Utc>) -> (String, String) {
    let offset = vietnam_offset();
    let today = now_utc.with_timezone(&offset).date_naive();
    let tomorrow = today + Duration::days(1);
    let countdown = format_countdown_vn(now_utc, r.event_at_secs);

    let event_dt = Utc
        .timestamp_opt(r.event_at_secs, 0)
        .single()
        .map(|u| u.with_timezone(&offset));

    let detail = match r.kind {
        ReminderKind::ClassThirtyMinutesBefore => {
            let day_prefix = match event_dt.map(|d| d.date_naive()) {
                Some(d) if d == today => "Hôm nay".to_string(),
                Some(d) if d == tomorrow => "Ngày mai".to_string(),
                Some(d) => d.format("%d/%m").to_string(),
                None => String::new(),
            };
            let fire_short = r.fire_label.split_whitespace().next().unwrap_or(&r.fire_label);
            format!(
                "{} {} • Phòng {} • Báo lúc {}",
                day_prefix, r.time_label, r.room, fire_short
            )
        }
        ReminderKind::ExamThreeDaysBefore => {
            let date_part = event_dt
                .map(|d| {
                    let wd = day_of_week_label(weekday_to_tlu_day(d.date_naive()));
                    format!("{}, {}", wd, d.format("%d/%m/%Y"))
                })
                .unwrap_or_default();
            let extra = if r.extra_note.is_empty() {
                String::new()
            } else {
                format!(", {}", r.extra_note)
            };
            format!(
                "Thi {} {} • Phòng {}{} • Báo lúc {}",
                r.time_label, date_part, r.room, extra, r.fire_label
            )
        }
    };

    (countdown, detail)
}

/// Build all upcoming local notifications:
/// - **Lịch thi**: 3 ngày trước giờ thi (ưu tiên cao nhất)
/// - **Lịch học**: chỉ lấy **hôm nay và ngày mai** (2 ngày), báo trước 30 phút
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
        let sbd_label = if !exam.exam_code.is_empty() {
            format!("SBD {}", exam.exam_code)
        } else {
            String::new()
        };
        let sbd_part = if !sbd_label.is_empty() {
            format!(", {sbd_label}")
        } else {
            String::new()
        };
        let weekday = day_of_week_label(weekday_to_tlu_day(exam_date));
        let time_str = exam_time.format("%H:%M").to_string();

        exam_reminders.push(ScheduledReminder {
            id: format!("tlu_exam_{}_{}", exam.id, exam.exam_date),
            kind: ReminderKind::ExamThreeDaysBefore,
            title: format!("Lịch thi: {}", exam.subject_name),
            body: format!(
                "Bạn sẽ thi môn {} lúc {} {}, ngày {} tại phòng {}{}.",
                exam.subject_name,
                time_str,
                weekday,
                exam_date.format("%d/%m/%Y"),
                room,
                sbd_part
            ),
            subject_name: exam.subject_name.clone(),
            room,
            time_label: time_str,
            extra_note: sbd_label,
            event_at_secs: exam_dt.timestamp(),
            fire_at_secs: fire_secs,
            fire_label: fire_dt.format("%H:%M %d/%m").to_string(),
        });
    }
    exam_reminders.sort_by_key(|r| r.event_at_secs);

    // 2. Class reminders: strictly TODAY and TOMORROW only (day_offset 0..2), firing 30 minutes before class
    let mut class_reminders = Vec::new();
    if let Some(sem) = semester {
        let _hour_map = build_hour_map(hours);
        let start_day = now_vn.date_naive();
        for day_offset in 0..2i64 {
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
                let event_secs = class_dt.timestamp();
                if event_secs <= now_secs + 10 {
                    continue;
                }
                let fire_dt = class_dt - Duration::minutes(30);
                let fire_secs = fire_dt.timestamp();
                let time_label = format!("{}–{}", s.start_time, s.end_time);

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
                        "30 phút nữa bạn sẽ học môn {} tại phòng {} ({}, tiết {}–{}).",
                        s.subject_name,
                        s.room,
                        time_label,
                        s.start_period,
                        s.end_period
                    ),
                    subject_name: s.subject_name.clone(),
                    room: s.room.clone(),
                    time_label,
                    extra_note: format!("Tiết {}–{}", s.start_period, s.end_period),
                    event_at_secs: event_secs,
                    fire_at_secs: fire_secs,
                    fire_label: fire_dt.format("%H:%M %d/%m").to_string(),
                });
            }
        }
    }
    class_reminders.sort_by_key(|r| r.event_at_secs);

    // Combine class alerts (today + tomorrow) and exam alerts, sorted by actual event time
    let mut combined = Vec::with_capacity(MAX_IOS_NOTIFICATIONS);
    for r in class_reminders {
        if combined.len() < MAX_IOS_NOTIFICATIONS {
            combined.push(r);
        }
    }
    for r in exam_reminders {
        if combined.len() < MAX_IOS_NOTIFICATIONS {
            combined.push(r);
        }
    }
    combined.sort_by_key(|r| r.event_at_secs);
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
/// Only reminders whose `fire_at_secs` is still in the future are scheduled with iOS.
/// Returns the number of reminders scheduled.
pub fn sync_ios_notifications(reminders: &[ScheduledReminder]) -> usize {
    let now_secs = Utc::now().timestamp();
    #[cfg(target_os = "ios")]
    {
        unsafe {
            tlu_ios_clear_scheduled_notifications();
        }
        let mut scheduled = 0usize;
        for r in reminders
            .iter()
            .filter(|r| r.fire_at_secs > now_secs + 10)
            .take(MAX_IOS_NOTIFICATIONS)
        {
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
        reminders
            .iter()
            .filter(|r| r.fire_at_secs > now_secs + 10)
            .take(MAX_IOS_NOTIFICATIONS)
            .count()
    }
}
