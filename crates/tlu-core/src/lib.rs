pub mod client;
pub mod conflict;
pub mod demo;
pub mod error;
pub mod gpa;
pub mod logger;
pub mod models;
pub mod notifications;
pub mod program;
pub mod resilience;
pub mod schedule;
pub mod storage;

pub use client::{TluClient, DEFAULT_TLU_BASE_URL};
pub use conflict::{
    detect_conflicts_against_enrolled, detect_conflicts_against_selected, slots_overlap,
    ScheduleConflict,
};
pub use demo::{build_demo_dataset, DemoDataset};
pub use error::{TluError, TluResult};
pub use gpa::{
    analyze_gpa_improvement, calculate_gpa, gpa4_to_letter, simulate_gpa_with_overrides,
    CustomSimulationResult, GpaImprovementAnalysis, GpaSummary, RetakeCandidate, RetakePlan,
    RetakePlanItem, SemesterGpa,
};
pub use logger::{
    clear_logs, export_logs_text, get_logs, log_error, log_info, log_warn, redact_sensitive,
    LogCategory, LogEntry, LogLevel,
};
pub use models::*;
pub use notifications::{
    build_upcoming_reminders, format_countdown_vn, format_reminder_display,
    request_ios_notification_permission, sync_ios_notifications, ReminderKind, ScheduledReminder,
    MAX_IOS_NOTIFICATIONS,
};
pub use program::{
    build_blocks_from_flat_subjects, is_excluded_gpa_block_name, is_excluded_gpa_subject,
    summarize_education_program,
};
pub use resilience::{
    backoff_delay_ms, failover_host_list, is_retryable_error, pick_main_exam_period,
    pick_main_register_period, HostHealth, TLU_MIRROR_HOSTS,
};
pub use schedule::{
    academic_week_for_date, class_phase, epoch_ms_to_vn_date, format_vn_date, max_semester_week,
    phase_split_week, registration_split_week, session_phase, sessions_for_date,
    sessions_for_registration_classes, sessions_for_week, today_vn, week_date_range,
    weekday_to_tlu_day, ScheduleSession, StudyPhase,
};
pub use storage::{
    clear_saved_accounts, load_pinned_courses_for, load_saved_accounts, remove_saved_account,
    save_pinned_courses_for, upsert_saved_account, PinnedCourse, SavedAccountCredentials,
};

/// Format VND amounts with dot separators (e.g., `5.400.000 đ`).
pub fn format_vnd(amount: f64) -> String {
    let negative = amount < 0.0;
    let rounded = amount.abs().round() as u64;
    let s = rounded.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3 + 4);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if negative {
        format!("-{formatted} đ")
    } else {
        format!("{formatted} đ")
    }
}

/// Produce a clean, concise course/fee label for a tuition line item.
/// Removes redundant generic `"Học phí"` headings and verbose prefixes like `"Học phí môn ..."`.
pub fn format_tuition_detail_label(fee_name: &str, note: &str) -> String {
    let fee_trim = fee_name.trim();
    let note_trim = note.trim();

    let fee_lower = fee_trim.to_lowercase();
    let fee_is_generic = fee_trim.is_empty()
        || matches!(
            fee_lower.as_str(),
            "học phí"
                | "hoc phi"
                | "học phí tín chỉ"
                | "hoc phi tin chi"
                | "học phí học kỳ"
                | "hoc phi hoc ky"
                | "thu học phí"
                | "thu hoc phi"
        );

    let raw = if !note_trim.is_empty() && fee_is_generic {
        note_trim.to_string()
    } else if !note_trim.is_empty() && note_trim.to_lowercase().contains(&fee_lower) {
        note_trim.to_string()
    } else if !fee_trim.is_empty() && !note_trim.is_empty() && !fee_is_generic {
        format!("{fee_trim} ({note_trim})")
    } else if !fee_trim.is_empty() {
        fee_trim.to_string()
    } else {
        "Học phí".to_string()
    };

    let prefixes = [
        "thu học phí lớp học phần",
        "thu học phí học phần",
        "thu học phí môn học",
        "thu học phí môn",
        "thu học phí lớp",
        "thu học phí",
        "học phí lớp học phần",
        "học phí học phần",
        "học phí môn học",
        "học phí môn",
        "học phí lớp",
        "hoc phi lop hoc phan",
        "hoc phi hoc phan",
        "hoc phi mon hoc",
        "hoc phi mon",
        "học phí",
        "hoc phi",
    ];

    let raw_lower = raw.to_lowercase();
    for pref in prefixes {
        if raw_lower.starts_with(pref) {
            let stripped: String = raw.chars().skip(pref.chars().count()).collect();
            let rest = stripped
                .trim_start_matches(|c: char| c.is_whitespace() || c == ':' || c == '-' || c == '–');
            if !rest.is_empty() {
                let mut chars = rest.chars();
                if let Some(first) = chars.next() {
                    return format!("{}{}", first.to_uppercase(), chars.as_str());
                }
            }
        }
    }

    raw
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{
        parse_auth_token, parse_current_user, parse_enrolled_courses, parse_exam_rooms,
        parse_registration_action, parse_registration_data, parse_student_marks, parse_tuition,
    };
    use chrono::NaiveDate;

    #[test]
    fn parses_oauth_token_and_preserves_raw_json() {
        let raw = r#"{"access_token":"abc123","token_type":"bearer","refresh_token":"ref456","expires_in":3599,"scope":"read write"}"#;
        let tok = parse_auth_token(raw).unwrap();
        assert_eq!(tok.access_token, "abc123");
        assert_eq!(tok.raw_json, raw);
        assert_eq!(tok.expires_in, 3599);
    }

    #[test]
    fn parses_current_user_person_id() {
        let raw = r#"{"id":10,"username":"2251060001","displayName":"Nguyen Van A","email":"a@e.tlu.edu.vn","person":{"id":98765}}"#;
        let user = parse_current_user(raw).unwrap();
        assert_eq!(user.person_id, 98765);
        assert_eq!(user.student_code, "2251060001");
        assert_eq!(user.full_name, "Nguyen Van A");
    }

    #[test]
    fn parses_enrolled_courses_and_weekly_sessions() {
        let raw = r#"[{
            "id": 100,
            "subjectName": "Giải tích 1",
            "subjectCode": "MATH101",
            "numberOfCredit": 3,
            "courseSubject": {
                "classCode": "66CNTT1",
                "lecturer": {"name": "TS. A"},
                "timetables": [{
                    "id": 1,
                    "weekIndex": 2,
                    "fromWeek": 1,
                    "toWeek": 10,
                    "startHour": {"id": 1, "indexNumber": 1},
                    "endHour": {"id": 3, "indexNumber": 3},
                    "room": {"name": "201-B5", "building": {"name": "B5"}}
                }]
            }
        }]"#;
        let courses = parse_enrolled_courses(raw).unwrap();
        assert_eq!(courses.len(), 1);
        let sessions_w5 = sessions_for_week(&courses, &CourseHour::default_tlu_hours(), 5);
        assert_eq!(sessions_w5.len(), 1);
        assert_eq!(sessions_w5[0].start_time, "07:00");
        assert_eq!(sessions_w5[0].end_time, "09:40");
        let sessions_w12 = sessions_for_week(&courses, &CourseHour::default_tlu_hours(), 12);
        assert!(sessions_w12.is_empty());
    }

    #[test]
    fn detects_registration_schedule_conflict() {
        let demo = build_demo_dataset();
        let selected: Vec<&RegistrationClass> = demo
            .registration
            .subjects
            .iter()
            .flat_map(|s| s.classes.iter())
            .filter(|c| c.is_selected)
            .collect();

        // Class 7010 is Monday periods 2-4, overlapping Rust (Monday periods 1-3)
        let conflicting_class = &demo.registration.subjects[1].classes[0];
        let conflicts = detect_conflicts_against_selected(conflicting_class, &selected);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].overlap_start_period, 2);
        assert_eq!(conflicts[0].overlap_end_period, 3);
        assert!(conflicts[0].describe().contains("Thứ 2"));

        // Class 7011 is Wednesday periods 1-3, no conflict
        let safe_class = &demo.registration.subjects[1].classes[1];
        assert!(detect_conflicts_against_selected(safe_class, &selected).is_empty());
    }

    #[test]
    fn calculates_gpa_with_retakes_and_non_gpa_subjects() {
        let raw = r#"[
            {"mark": 4.8, "markQT": 5.0, "markTHI": 4.7, "charMark": "D", "studyTime": 1, "examRound": 1,
             "subject": {"subjectCode": "CSE101", "subjectName": "CS", "numberOfCredit": 3, "isCalculateMark": true},
             "semester": {"id": 1, "semesterCode": "1_2025", "semesterName": "HK1"}},
            {"mark": 9.0, "markQT": 9.0, "markTHI": 9.0, "charMark": "A", "studyTime": 2, "examRound": 1,
             "subject": {"subjectCode": "CSE101", "subjectName": "CS", "numberOfCredit": 3, "isCalculateMark": true},
             "semester": {"id": 2, "semesterCode": "2_2025", "semesterName": "HK2"}},
            {"mark": 7.5, "markQT": 7.5, "markTHI": 7.5, "charMark": "B", "studyTime": 1, "examRound": 1,
             "subject": {"subjectCode": "PE101", "subjectName": "GDTC", "numberOfCredit": 1, "isCalculateMark": false},
             "semester": {"id": 1, "semesterCode": "1_2025", "semesterName": "HK1"}}
        ]"#;
        let marks = parse_student_marks(raw).unwrap();
        let gpa = calculate_gpa(&marks);
        // CSE101 retaken from D (1.0) to A (4.0) -> only A counted for 3 credits; PE101 excluded from GPA
        assert_eq!(gpa.total_counted_credits, 3);
        assert_eq!(gpa.total_passed_credits, 4);
        assert!((gpa.gpa_4 - 4.0).abs() < 0.001);
        assert_eq!(gpa.standing, "Xuất sắc");

        // Verify strict TLU 5-tier scale ABCDF -> 4, 3, 2, 1, 0
        assert_eq!(crate::gpa::letter_to_gpa4("A"), Some(4.0));
        assert_eq!(crate::gpa::letter_to_gpa4("B"), Some(3.0));
        assert_eq!(crate::gpa::letter_to_gpa4("C"), Some(2.0));
        assert_eq!(crate::gpa::letter_to_gpa4("D"), Some(1.0));
        assert_eq!(crate::gpa::letter_to_gpa4("F"), Some(0.0));
        assert_eq!(crate::gpa::letter_to_gpa4("B+"), None);
    }

    #[test]
    fn parses_exam_rooms_tuition_and_registration_pascal_case() {
        let exam_raw = r#"[{"id":1,"subjectName":"Toán","examCode":"012","examRoom":{"examDate":1735689600000,"startHour":{"startString":"07:30"},"room":{"name":"101-B5","building":{"name":"B5"}},"examMethod":{"name":"Viết"}}}]"#;
        let rooms = parse_exam_rooms(exam_raw, 1).unwrap();
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0].exam_code, "012");
        assert_eq!(rooms[0].room_name, "101-B5");

        let tuition_raw = r#"{"totalReceiveAble":5000000,"totalReceived":2000000,"differenceAmount":3000000,"receiveAbleDtos":[{"id":1,"amount":5000000,"amountReceived":2000000,"isComplete":false,"semester":{"semesterName":"HK1"},"details":[{"feeItem":{"name":"Học phí"},"amount":5000000,"totalAmount":5000000}]}]}"#;
        let tuition = parse_tuition(tuition_raw).unwrap();
        assert_eq!(tuition.remaining_amount, 3_000_000.0);
        assert_eq!(tuition.items.len(), 1);

        let reg_raw = r#"{"CourseRegisterViewObject":{"ListSubjectRegistrationDtos":[{"SubjectName":"Rust","NumberOfCredit":3,"CourseSubjectDtos":[{"Id":9,"Code":"R1","MaxStudent":40,"NumberStudent":10,"IsSelected":false,"IsFullClass":false,"Timetables":[]}]}]}}"#;
        let reg = parse_registration_data(79, reg_raw).unwrap();
        assert_eq!(reg.subjects.len(), 1);
        assert_eq!(reg.subjects[0].classes[0].code, "R1");

        let act = parse_registration_action(r#"{"Status":0,"Message":"Đăng ký thành công"}"#).unwrap();
        assert!(act.success);
    }

    #[test]
    fn formats_vnd_and_academic_week() {
        assert_eq!(format_vnd(5_400_000.0), "5.400.000 đ");
        assert_eq!(format_vnd(0.0), "0 đ");

        let sem = Semester {
            id: 1,
            semester_code: "1".to_string(),
            semester_name: "HK1".to_string(),
            // 2026-09-07 00:00:00 UTC+7 (Monday)
            start_date: 1788714000000,
            end_date: 0,
            is_current: true,
            ordinal_numbers: 1,
            register_periods: vec![],
        };
        let d = NaiveDate::from_ymd_opt(2026, 9, 16).unwrap();
        assert_eq!(academic_week_for_date(&sem, d), 2);
    }

    #[test]
    fn parses_education_program_blocks_and_progress() {
        let info_json = r#"[{
            "student": {
                "enrollmentClass": {
                    "classCode": "66CNTT1",
                    "program": {"id": 42, "name": "Kỹ thuật phần mềm"},
                    "speciality": {"name": "Công nghệ thông tin"},
                    "department": {"name": "Khoa CNTT"},
                    "courseyear": {"name": "K66"}
                }
            }
        }]"#;
        let info = crate::client::parse_program_info_from_summary(info_json).unwrap();
        assert_eq!(info.program_id, 42);
        assert_eq!(info.class_code, "66CNTT1");

        let tree_json = r#"{"content": [
            {
                "id": 1, "blockType": 1, "displayName": "Kiến thức đại cương",
                "passedCredits": 6, "totalCredit": 9, "isComplete": false,
                "listProgramSubject": [
                    {"id": 11, "subject": {"subjectCode": "MATH101", "subjectName": "Giải tích 1", "numberOfCredit": 3}, "hasMark": true, "result": 1},
                    {"id": 12, "subject": {"subjectCode": "MATH201", "subjectName": "Giải tích 2", "numberOfCredit": 3}, "hasMark": true, "result": 1},
                    {"id": 13, "subject": {"subjectCode": "PHYS101", "subjectName": "Vật lý đại cương", "numberOfCredit": 3}, "hasMark": false, "result": 0}
                ],
                "children": []
            },
            {
                "id": 2, "blockType": 2, "displayName": "Giáo dục thể chất",
                "passedCredits": 1, "totalCredit": 3, "isComplete": false,
                "listProgramSubject": [
                    {"id": 21, "subject": {"subjectCode": "PE101", "subjectName": "GDTC 1", "numberOfCredit": 1}, "hasMark": true, "result": 1},
                    {"id": 22, "subject": {"subjectCode": "PE102", "subjectName": "GDTC 2", "numberOfCredit": 2}, "hasMark": false, "result": 0}
                ],
                "children": []
            }
        ]}"#;
        let blocks = crate::client::parse_education_program_blocks(tree_json).unwrap();
        let progress = summarize_education_program(info, blocks, &[]);
        assert_eq!(progress.total_required_credits, 12);
        assert_eq!(progress.total_passed_credits, 7);
        assert_eq!(progress.remaining_credits, 5);
        // Only MATH/PHYS block counts toward GPA remaining credits (3 TC), GDTC (2 TC) is excluded
        assert_eq!(progress.remaining_gpa_credits, 3);
        assert!((progress.completion_percent - 58.3).abs() < 0.2);
    }

    #[test]
    fn analyzes_gpa_improvement_to_b_and_a() {
        let demo = build_demo_dataset();
        let analysis = analyze_gpa_improvement(&demo.grades, 3.20, 0, 3.0);
        assert!(!analysis.candidates.is_empty());
        // Candidate with lowest grade (D = 1.0) should rank first
        assert_eq!(analysis.candidates[0].current_letter, "D");
        assert!((analysis.candidates[0].current_gpa4 - 1.0).abs() < 0.001);
        // Improving selected courses to A (4.0) should hit 3.20
        assert!(analysis.plan_to_a.reaches_target);
        assert!(analysis.plan_to_a.resulting_gpa >= 3.20);
        assert!(!analysis.plan_to_a.items.is_empty());

        // Custom simulation with the recommended plan_to_a overrides must match
        let mut overrides = std::collections::HashMap::new();
        for item in &analysis.plan_to_a.items {
            overrides.insert(item.subject_code.to_uppercase(), item.to_gpa4);
        }
        let sim = simulate_gpa_with_overrides(&demo.grades, 3.20, 0, 3.0, &overrides);
        assert!(sim.reaches_target);
        assert!(sim.simulated_gpa >= 3.20);
        assert_eq!(sim.retake_credits, analysis.plan_to_a.total_retake_credits);
    }

    #[test]
    fn picks_main_semester_exam_period_over_special_periods() {
        let periods = vec![
            ExamPeriod {
                id: 1,
                exam_period_code: "TA".to_string(),
                name: "Ôn thi Chuẩn đầu ra ngoại ngữ".to_string(),
                start_date: 0,
                end_date: 0,
                number_of_exam_days: 5,
            },
            ExamPeriod {
                id: 2,
                exam_period_code: "PHU".to_string(),
                name: "Học kỳ phụ - Đợt 1".to_string(),
                start_date: 0,
                end_date: 0,
                number_of_exam_days: 5,
            },
            ExamPeriod {
                id: 3,
                exam_period_code: "CHINH".to_string(),
                name: "Học kỳ chính - Đợt 1".to_string(),
                start_date: 0,
                end_date: 0,
                number_of_exam_days: 14,
            },
        ];

        let picked = pick_main_exam_period(&periods).unwrap();
        assert_eq!(picked.id, 3);
        assert!(picked.name.contains("Học kỳ chính"));

        let hosts = failover_host_list("https://sinhvien1.tlu.edu.vn/");
        assert_eq!(hosts, vec!["https://sinhvien1.tlu.edu.vn".to_string()]);
        assert!(!hosts.iter().any(|h| h.contains("sinhvien.tlu.edu.vn")));
        assert!(!hosts.iter().any(|h| h.contains("sv.tlu.edu.vn")));
        assert!(is_retryable_error(&TluError::Server {
            status: 502,
            message: "Bad Gateway".to_string()
        }));
        assert!(!is_retryable_error(&TluError::InvalidCredentials));
    }

    #[test]
    fn schedules_exam_3_days_before_and_today_tomorrow_classes_realtime() {
        let demo = build_demo_dataset();
        let now = chrono::Utc::now();
        let reminders = build_upcoming_reminders(
            now,
            demo.semesters.first(),
            &demo.courses,
            &demo.course_hours,
            &demo.exam_rooms,
        );
        assert!(!reminders.is_empty());
        assert!(reminders.len() <= MAX_IOS_NOTIFICATIONS);

        let exam_alerts: Vec<_> = reminders
            .iter()
            .filter(|r| r.kind == ReminderKind::ExamThreeDaysBefore)
            .collect();
        let class_alerts: Vec<_> = reminders
            .iter()
            .filter(|r| r.kind == ReminderKind::ClassThirtyMinutesBefore)
            .collect();

        assert!(!exam_alerts.is_empty());
        assert!(exam_alerts[0].title.starts_with("Lịch thi: "));
        assert!(exam_alerts[0].body.starts_with("Bạn sẽ thi môn "));
        assert!(exam_alerts[0].body.contains(" lúc "));
        assert!(exam_alerts[0].body.contains(", ngày "));
        assert!(exam_alerts[0].body.contains(" tại phòng "));
        assert!(!exam_alerts[0].body.contains("3 ngày"));
        // Verify first demo exam (in 4 days) fires ~1 day from now (3 days prior)
        let diff_hours = (exam_alerts[0].fire_at_secs - now.timestamp()) / 3600;
        assert!(diff_hours >= 0 && diff_hours <= 48);

        // Every class reminder must be strictly within today + tomorrow (<= 48h away)
        for ca in &class_alerts {
            assert!(ca.body.starts_with("30 phút nữa bạn sẽ học môn "));
            assert!(ca.body.contains(" tại phòng "));
            let hrs_until = (ca.event_at_secs - now.timestamp()) / 3600;
            assert!(hrs_until >= 0 && hrs_until <= 48);
            let (countdown, detail) = format_reminder_display(ca, now);
            assert!(countdown.starts_with("Còn "));
            assert!(!detail.contains("30 phút nữa"));
            assert!(!detail.contains("Báo lúc"));
        }

        // Realtime countdown formatting checks
        assert_eq!(format_countdown_vn(now, now.timestamp() + 25 * 60), "Còn 25 phút");
        assert_eq!(
            format_countdown_vn(now, now.timestamp() + 2 * 3600 + 15 * 60),
            "Còn 2 giờ 15 phút"
        );
        assert_eq!(
            format_countdown_vn(now, now.timestamp() + 3 * 86400 + 4 * 3600),
            "Còn 3 ngày 4 giờ"
        );
    }

    #[test]
    fn cleans_redundant_tuition_labels() {
        assert_eq!(
            format_tuition_detail_label(
                "Học phí",
                "Học phí môn Cấu trúc dữ liệu và giải thuật (3 TC)"
            ),
            "Cấu trúc dữ liệu và giải thuật (3 TC)"
        );
        assert_eq!(
            format_tuition_detail_label("Học phí tín chỉ", "Học phí học phần Giải tích 2"),
            "Giải tích 2"
        );
        assert_eq!(
            format_tuition_detail_label("Học phí môn Lập trình Rust", ""),
            "Lập trình Rust"
        );
        assert_eq!(
            format_tuition_detail_label("Bảo hiểm y tế", "2026-2027"),
            "Bảo hiểm y tế (2026-2027)"
        );
        assert_eq!(format_tuition_detail_label("Học phí", ""), "Học phí");
    }

    #[test]
    fn classifies_phase_1_phase_2_and_full_semester() {
        let demo = build_demo_dataset();
        let mut base = sessions_for_week(&demo.courses, &demo.course_hours, 1)
            .into_iter()
            .next()
            .expect("demo has sessions");
        let mk = |from: u8, to: u8, b: &mut ScheduleSession| {
            b.from_week = from;
            b.to_week = to;
            b.clone()
        };
        let s1 = mk(1, 8, &mut base);
        let s2 = mk(9, 16, &mut base);
        let s3 = mk(1, 16, &mut base);
        let split = phase_split_week(&[s1.clone(), s2.clone(), s3.clone()]);
        assert_eq!(split, 8);
        assert_eq!(session_phase(&s1, split), StudyPhase::Phase1);
        assert_eq!(session_phase(&s2, split), StudyPhase::Phase2);
        assert_eq!(session_phase(&s3, split), StudyPhase::FullSemester);
        assert_eq!(StudyPhase::Phase1.label(), "Giai đoạn 1");

        // Verify class_phase & registration_split_week
        let mut p1_cls = demo.registration.subjects[0].classes[0].clone();
        p1_cls.timetables[0].from_week = 1;
        p1_cls.timetables[0].to_week = 8;
        let mut p2_cls = demo.registration.subjects[0].classes[0].clone();
        p2_cls.timetables[0].from_week = 9;
        p2_cls.timetables[0].to_week = 16;
        let reg_split = registration_split_week(None, &[p1_cls.clone(), p2_cls.clone()], 0);
        assert_eq!(reg_split, 8);
        assert_eq!(class_phase(&p1_cls, reg_split), StudyPhase::Phase1);
        assert_eq!(class_phase(&p2_cls, reg_split), StudyPhase::Phase2);
    }

    #[test]
    fn redacts_secrets_and_exports_diagnostic_logs() {
        let scrubbed = redact_sensitive(
            r#"POST auth password=MySecret123&grant_type=password {"access_token":"tok_abc","refresh_token":"ref_xyz"} Bearer secret_jwt_999"#,
        );
        assert!(!scrubbed.contains("MySecret123"));
        assert!(!scrubbed.contains("tok_abc"));
        assert!(!scrubbed.contains("ref_xyz"));
        assert!(!scrubbed.contains("secret_jwt_999"));
        assert!(scrubbed.contains("[REDACTED]"));

        log_error(
            LogCategory::Reg,
            "Đăng ký thất bại CSE101",
            "HTTP 502 Bad Gateway",
        );
        let entries = get_logs();
        assert!(entries.iter().any(|e| e.message.contains("CSE101")));
        let text = export_logs_text(&entries);
        assert!(text.contains("ĐK MÔN"));
        assert!(text.contains("HTTP 502 Bad Gateway"));
    }

    #[test]
    fn saves_multiple_accounts_without_overwriting_and_removes_individually() {
        clear_saved_accounts();
        let a = SavedAccountCredentials {
            person_id: 1001,
            student_code: "2251060001".to_string(),
            student_name: "Nguyễn Văn A".to_string(),
            class_name: "64CNTT1".to_string(),
            password: "pw_a".to_string(),
            base_url: "https://sinhvien1.tlu.edu.vn".to_string(),
        };
        let b = SavedAccountCredentials {
            person_id: 1002,
            student_code: "2251060002".to_string(),
            student_name: "Trần Thị B".to_string(),
            class_name: "64KTPM2".to_string(),
            password: "pw_b".to_string(),
            base_url: "https://sinhvien1.tlu.edu.vn".to_string(),
        };

        let after_a = upsert_saved_account(a.clone()).unwrap();
        assert_eq!(after_a.len(), 1);
        let after_b = upsert_saved_account(b.clone()).unwrap();
        assert_eq!(after_b.len(), 2);
        assert_eq!(after_b[0].student_code, "2251060002");
        assert_eq!(after_b[1].student_code, "2251060001");
        assert_eq!(after_b[1].class_name, "64CNTT1");

        // Removing B keeps A intact
        let after_rm = remove_saved_account("2251060002", "https://sinhvien1.tlu.edu.vn").unwrap();
        assert_eq!(after_rm.len(), 1);
        assert_eq!(after_rm[0].student_name, "Nguyễn Văn A");

        clear_saved_accounts();
    }

    #[test]
    fn summarizes_html_error_pages_cleanly() {
        let aspnet_404 = "<!DOCTYPE html><html><head><title>The resource cannot be found.</title></head><body><h1>Server Error</h1></body></html>";
        let msg_404 = client::summarize_error_body(404, aspnet_404);
        assert!(msg_404.contains("sinhvien1.tlu.edu.vn"));
        assert!(!msg_404.contains("<html"));

        let nginx_502 = "<html><body>502 Bad Gateway</body></html>";
        let msg_502 = client::summarize_error_body(502, nginx_502);
        assert!(msg_502.contains("quá tải"));
        assert!(!msg_502.contains("<html"));
    }
}

