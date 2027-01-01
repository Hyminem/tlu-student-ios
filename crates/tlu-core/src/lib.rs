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
pub mod sv_portal;

pub use client::{TluClient, DEFAULT_TLU_BASE_URL};
pub use sv_portal::{is_default_class_for_student, pmt_encrypt_password};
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
    use crate::sv_portal::{
        decode_html_entities, parse_asc_action_json, parse_ctk_blocks_from_html,
        parse_grades_from_html, parse_open_classes_html, parse_registration_subjects_html,
        parse_semesters_from_select, parse_tuition_from_kendo_json, pmt_encrypt_password,
    };
    use chrono::NaiveDate;

    #[test]
    fn encrypts_password_identically_to_sv_tlu_pmt_ems() {
        // Golden vector verified against Node.js CryptoJS PBKDF2-SHA1 + AES-128-CBC (PKCS7)
        let cipher = pmt_encrypt_password("TestPass123", "8acb52a6feb8dfdaeac8e16ad28e913e");
        assert_eq!(cipher, "5GFlf5P0pwUR6PtsTamo6Q==");
    }

    #[test]
    fn parses_sv_tlu_semesters_and_html_entities() {
        assert_eq!(
            decode_html_entities("T&#224;i ch&#237;nh &amp; Ng&#226;n h&#224;ng"),
            "Tài chính & Ngân hàng"
        );
        let html = r#"<select id="IDDot"><option value="">Chọn học kỳ</option><option value="15">HK 1 2026-2027</option><option value="16" selected="selected">HK 2 2026-2027</option></select>"#;
        let sems = parse_semesters_from_select(html, "IDDot");
        assert_eq!(sems.len(), 2);
        assert_eq!(sems[0].id, 16);
        assert!(sems[0].is_current);
        assert_eq!(sems[0].semester_name, "HK 2 2026-2027");
    }

    #[test]
    fn parses_sv_tlu_kendo_tuition_and_registration_html() {
        let kendo = r#"{"Data":[{"Items":[{"IDDot":15,"Dot":"HK 1 2026-2027","NoiDung":"Tín dụng ngân hàng","SoTinChi":3,"MucNop":1500000,"SoTienNop":1000000,"TruNo":0,"KhauTru":0}]}],"Total":1}"#;
        let tuition = parse_tuition_from_kendo_json(kendo).unwrap();
        assert_eq!(tuition.items.len(), 1);
        assert!((tuition.total_payable - 1_500_000.0).abs() < 0.01);
        assert!((tuition.remaining_amount - 500_000.0).abs() < 0.01);

        let subj_html = r#"<tbody><tr data-id="1145" data-mamh="BC221" data-mahpduochoc="BC221" data-mhmaster=""><td></td><td>1</td><td>BC221</td><td>B&#243;ng chuyền</td><td>1</td></tr></tbody>"#;
        let subjs = parse_registration_subjects_html(subj_html);
        assert_eq!(subjs.len(), 1);
        assert_eq!(subjs[0].subject_code, "BC221");
        assert_eq!(subjs[0].subject_name, "Bóng chuyền");
        assert_eq!(subjs[0].credits, 1);

        // Test 3-column ASC LopHocPhanChoDangKy HTML (STT | Thông tin lớp HP | Đã đăng ký)
        let cls_html = r#"<tbody><tr onclick="SelectLopHocPhanChoDangKy(this);" data-guidlhp="abc-guid-1" data-mhmaster=""><td>1</td><td>Bóng chuyền<br/>Trạng thái: Chờ sinh viên đăng ký<br/>Mã lớp học phần: 262_BC221_01</td><td>45/60</td></tr></tbody>"#;
        let classes = parse_open_classes_html(cls_html, 16, "BC221", "Bóng chuyền", 1, "");
        assert_eq!(classes.len(), 1);
        assert_eq!(classes[0].code, "262_BC221_01");
        assert_eq!(classes[0].number_student, 45);
        assert_eq!(classes[0].max_student, 60);
        assert!(!classes[0].is_full);
        assert_eq!(classes[0].raw_json["guid_lhp"], "abc-guid-1");

        // Test 2-column ASC ChiTietLopHocPhanChoDangKy HTML
        let detail_html = r#"<tbody><tr class="tr-chitietlichdangky" data-guididdk="dk-guid-9" data-nhomth="1"><td>1</td><td>Thứ 2 (Tiết 1 - 3)<br/>Phòng: 305-C1<br/>GV: Nguyễn Văn A<br/>19/01/2027 - 15/03/2027</td></tr></tbody>"#;
        let (slots, guid_dk, nhom) = crate::sv_portal::parse_class_detail_slots_html(detail_html, 0);
        assert_eq!(guid_dk.as_deref(), Some("dk-guid-9"));
        assert_eq!(nhom, Some(1));
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].day_of_week, 2);
        assert_eq!(slots[0].start_hour, 1);
        assert_eq!(slots[0].end_hour, 3);

        let ok = parse_asc_action_json(r#"{"Code":"00","Message":"Đăng ký thành công"}"#).unwrap();
        assert!(ok.success);
        let err = parse_asc_action_json(r#"{"Code":"01","ExceptionMessage":"Lớp đã đầy"}"#);
        assert!(err.is_err());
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

        let conflicting_class = &demo.registration.subjects[1].classes[0];
        let conflicts = detect_conflicts_against_selected(conflicting_class, &selected);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].overlap_start_period, 2);
        assert_eq!(conflicts[0].overlap_end_period, 3);
        assert!(conflicts[0].describe().contains("Thứ 2"));

        let safe_class = &demo.registration.subjects[1].classes[1];
        assert!(detect_conflicts_against_selected(safe_class, &selected).is_empty());
    }

    #[test]
    fn calculates_gpa_with_retakes_and_non_gpa_subjects() {
        let grades_html = r#"<tbody>
            <tr><td colspan="10" class="row-head">1_2025_2026</td></tr>
            <tr><td>1</td><td>251_CSE101_66CNTT1</td><td>Tin học</td><td>3</td><td title="DiemTBThuongKy">5.0</td><td title="DiemThi">4.7</td><td title="DiemTongKet">4.8</td><td title="DiemTinChi">1.0</td><td title="DiemChu">D</td><td></td></tr>
            <tr><td>2</td><td>251_PE101_66CNTT1</td><td>Giáo dục thể chất 1</td><td>1</td><td title="DiemTBThuongKy">7.5</td><td title="DiemThi">7.5</td><td title="DiemTongKet">7.5</td><td title="DiemTinChi">3.0</td><td title="DiemChu">B</td><td></td></tr>
            <tr><td colspan="10" class="row-head">2_2025_2026</td></tr>
            <tr><td>3</td><td>252_CSE101_66CNTT1</td><td>Tin học</td><td>3</td><td title="DiemTBThuongKy">9.0</td><td title="DiemThi">9.0</td><td title="DiemTongKet">9.0</td><td title="DiemTinChi">4.0</td><td title="DiemChu">A</td><td></td></tr>
        </tbody>"#;
        let (marks, inferred_class) = parse_grades_from_html(grades_html);
        assert_eq!(inferred_class, "66CNTT1");
        let gpa = calculate_gpa(&marks);
        assert_eq!(gpa.total_counted_credits, 3);
        assert_eq!(gpa.total_passed_credits, 4);
        assert!((gpa.gpa_4 - 4.0).abs() < 0.001);
        assert_eq!(gpa.standing, "Xuất sắc");

        assert_eq!(crate::gpa::letter_to_gpa4("A"), Some(4.0));
        assert_eq!(crate::gpa::letter_to_gpa4("B"), Some(3.0));
        assert_eq!(crate::gpa::letter_to_gpa4("C"), Some(2.0));
        assert_eq!(crate::gpa::letter_to_gpa4("D"), Some(1.0));
        assert_eq!(crate::gpa::letter_to_gpa4("F"), Some(0.0));
        assert_eq!(crate::gpa::letter_to_gpa4("B+"), None);
    }

    #[test]
    fn formats_vnd_and_academic_week() {
        assert_eq!(format_vnd(5_400_000.0), "5.400.000 đ");
        assert_eq!(format_vnd(0.0), "0 đ");

        let sem = Semester {
            id: 1,
            semester_code: "1".to_string(),
            semester_name: "HK1".to_string(),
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
    fn parses_sv_tlu_ctk_blocks_and_progress() {
        let ctk_html = r#"
            <span class="section-text">Khối kiến thức: Giáo dục đại cương &gt; Khoa học tự nhiên</span>
            <table><tbody>
                <tr><td>1</td><td>1</td><td>Giải tích 1</td><td>MATH101</td><td></td><td></td><td></td><td>3</td><td>45</td><td>0</td><td></td><td><i class="fa fa-check-circle-o ketqua-icon"></i></td></tr>
                <tr><td>2</td><td>2</td><td>Vật lý đại cương</td><td>PHYS101</td><td></td><td></td><td></td><td>3</td><td>45</td><td>0</td><td></td><td></td></tr>
            </tbody></table>
            <span class="section-text">Khối kiến thức: Giáo dục đại cương &gt; Giáo dục thể chất</span>
            <table><tbody>
                <tr><td>3</td><td>1</td><td>Cầu lông</td><td>CL111</td><td></td><td></td><td></td><td>1</td><td>30</td><td>0</td><td></td><td><i class="fa fa-check-circle-o ketqua-icon"></i></td></tr>
                <tr><td>4</td><td>2</td><td>Điền kinh</td><td>DK111</td><td></td><td></td><td></td><td>2</td><td>30</td><td>0</td><td></td><td></td></tr>
            </tbody></table>
        "#;
        let progress = parse_ctk_blocks_from_html(ctk_html, &[], "66TCNH1");
        assert_eq!(progress.program_info.class_code, "66TCNH1");
        assert_eq!(progress.total_required_credits, 9);
        assert_eq!(progress.total_passed_credits, 4);
        assert_eq!(progress.remaining_credits, 5);
        assert_eq!(progress.remaining_gpa_credits, 3);
    }

    #[test]
    fn analyzes_gpa_improvement_to_b_and_a() {
        let demo = build_demo_dataset();
        let analysis = analyze_gpa_improvement(&demo.grades, 3.20, 0, 3.0);
        assert!(!analysis.candidates.is_empty());
        assert_eq!(analysis.candidates[0].current_letter, "D");
        assert!((analysis.candidates[0].current_gpa4 - 1.0).abs() < 0.001);
        assert!(analysis.plan_to_a.reaches_target);
        assert!(analysis.plan_to_a.resulting_gpa >= 3.20);
        assert!(!analysis.plan_to_a.items.is_empty());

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

        let hosts = failover_host_list("https://sv.tlu.edu.vn/");
        assert_eq!(hosts, vec!["https://sv.tlu.edu.vn".to_string()]);
        assert!(!hosts.iter().any(|h| h.contains("sinhvien1.tlu.edu.vn")));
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
            base_url: "https://sv.tlu.edu.vn".to_string(),
        };
        let b = SavedAccountCredentials {
            person_id: 1002,
            student_code: "2251060002".to_string(),
            student_name: "Trần Thị B".to_string(),
            class_name: "64KTPM2".to_string(),
            password: "pw_b".to_string(),
            base_url: "https://sv.tlu.edu.vn".to_string(),
        };

        let after_a = upsert_saved_account(a.clone()).unwrap();
        assert_eq!(after_a.len(), 1);
        let after_b = upsert_saved_account(b.clone()).unwrap();
        assert_eq!(after_b.len(), 2);
        assert_eq!(after_b[0].student_code, "2251060002");
        assert_eq!(after_b[1].student_code, "2251060001");
        assert_eq!(after_b[1].class_name, "64CNTT1");

        // Removing B keeps A intact
        let after_rm = remove_saved_account("2251060002", "https://sv.tlu.edu.vn").unwrap();
        assert_eq!(after_rm.len(), 1);
        assert_eq!(after_rm[0].student_name, "Nguyễn Văn A");

        clear_saved_accounts();
    }

    #[test]
    fn summarizes_html_error_pages_cleanly() {
        let aspnet_404 = "<!DOCTYPE html><html><head><title>The resource cannot be found.</title></head><body><h1>Server Error</h1></body></html>";
        let msg_404 = client::summarize_error_body(404, aspnet_404);
        assert!(msg_404.contains("sv.tlu.edu.vn"));
        assert!(!msg_404.contains("<html"));

        let nginx_502 = "<html><body>502 Bad Gateway</body></html>";
        let msg_502 = client::summarize_error_body(502, nginx_502);
        assert!(msg_502.contains("quá tải"));
        assert!(!msg_502.contains("<html"));
    }

    #[test]
    fn detects_student_class_and_default_cohort_sections() {
        let profile_html = r#"
            <div class="profile">
                <span>Họ và tên: <b>Nguyễn Văn Mẫu</b></span>
                <span>Lớp học: <b>66TCNH1</b></span>
                <span>MSSV: <b>2251060099</b></span>
            </div>
        "#;
        let user = sv_portal::parse_profile_from_html(profile_html, "2251060099");
        assert_eq!(user.full_name, "Nguyễn Văn Mẫu");
        assert_eq!(user.class_name, "66TCNH1");

        // Exact sv.tlu.edu.vn HocPhanDaDangKy markup (`</span>:` before class name)
        let har_html = r#"<td style="width:200px;"><span lang="dangkyhocphan-lophoc">Lớp học</span>: 66TCNH1 </td>"#;
        assert_eq!(
            sv_portal::extract_student_class_from_html(har_html).as_deref(),
            Some("66TCNH1")
        );

        let open_html = r#"
            <table>
                <tbody>
                    <tr data-guidlhp="guid-1">
                        <td>1</td>
                        <td>
                            <div class="name">Tài chính doanh nghiệp</div>
                            <div>Trạng thái: Đang lên kế hoạch</div>
                            <div>Mã lớp học phần: 262_FIN201_66TCNH1_01</div>
                            <div>Lớp học dự kiến: 66TCNH1</div>
                        </td>
                        <td>45/60</td>
                    </tr>
                    <tr data-guidlhp="guid-2">
                        <td>2</td>
                        <td>
                            <div class="name">Tài chính doanh nghiệp</div>
                            <div>Mã lớp học phần: 262_FIN201_66TCNH10_01</div>
                            <div>Lớp học dự kiến: 66TCNH10</div>
                        </td>
                        <td>30/60</td>
                    </tr>
                    <tr data-guidlhp="guid-3">
                        <td>3</td>
                        <td>
                            <div class="name">Tài chính doanh nghiệp</div>
                            <div>Mã lớp học phần: 262_FIN201_66TCNH2_01</div>
                        </td>
                        <td>20/60</td>
                    </tr>
                </tbody>
            </table>
        "#;
        let classes = sv_portal::parse_open_classes_html(
            open_html,
            101,
            "FIN201",
            "Tài chính doanh nghiệp",
            3,
            "FIN201",
        );
        assert_eq!(classes.len(), 3);
        assert!(is_default_class_for_student(&classes[0], "66TCNH1"));
        assert!(!is_default_class_for_student(&classes[1], "66TCNH1"));
        assert!(!is_default_class_for_student(&classes[2], "66TCNH1"));
        assert!(!is_default_class_for_student(&classes[0], ""));
    }

    #[test]
    fn parses_arrow_periods_and_colspan_progress_schedule() {
        // 1. Real sv.tlu.edu.vn open class row (`Mã lớp học phần: BAIB40602 - 66TCNH2`)
        let open_html = r#"
            <table><tbody>
                <tr data-guidlhp="guid-baib">
                    <td>1</td>
                    <td>
                        <div>Thanh toán quốc tế</div>
                        <div>Trạng thái: Mở lớp</div>
                        <div>Mã lớp học phần: BAIB40602 - 66TCNH2</div>
                    </td>
                    <td>12/60</td>
                </tr>
            </tbody></table>
        "#;
        let classes = sv_portal::parse_open_classes_html(
            open_html,
            200,
            "BAIB406",
            "Thanh toán quốc tế",
            3,
            "BAIB406",
        );
        assert_eq!(classes.len(), 1);
        assert_eq!(classes[0].code, "BAIB40602 - 66TCNH2");
        assert!(is_default_class_for_student(&classes[0], "66TCNH2"));
        assert!(!is_default_class_for_student(&classes[0], "66TCNH1"));

        // 2. Real sv.tlu.edu.vn detail HTML with `Tiết 9 -> 10` and multiple `Lịch học:` blocks
        let detail_html = r#"
            <table><tbody>
                <tr data-guididdk="dk-1">
                    <td>1</td>
                    <td>
                        Lịch học: LT - Thứ 3 (Tiết 9 -> 10 )<br/>
                        Cơ sở: Cơ sở Hà Nội<br/>
                        Dãy nhà: Nhà A4<br/>
                        Phòng: 234-A4<br/>
                        GV: Nguyễn Huyền Linh,Nguyễn Thị Vân Anh<br/>
                        19/01/2027 - 16/02/2027<br/>
                        Lịch học: LT - Thứ 6 (Tiết 9 -> 10 )<br/>
                        Cơ sở: Cơ sở Hà Nội<br/>
                        Dãy nhà: Nhà B5<br/>
                        Phòng: 307-B5<br/>
                        GV: Nguyễn Huyền Linh,Nguyễn Thị Vân Anh<br/>
                        19/03/2027 - 19/03/2027
                    </td>
                </tr>
            </tbody></table>
        "#;
        let (slots, guid_dk, _) = sv_portal::parse_class_detail_slots_html(detail_html, 0);
        assert_eq!(guid_dk.as_deref(), Some("dk-1"));
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].day_of_week, 3);
        assert_eq!(slots[0].start_hour, 9);
        assert_eq!(slots[0].end_hour, 10);
        assert_eq!(slots[0].room_name, "234-A4");
        assert_eq!(slots[0].building_name, "Nhà A4");
        assert_eq!(slots[0].teacher_name, "Nguyễn Huyền Linh,Nguyễn Thị Vân Anh");
        assert_eq!(slots[1].day_of_week, 6);
        assert_eq!(slots[1].start_hour, 9);
        assert_eq!(slots[1].end_hour, 10);
        assert_eq!(slots[1].room_name, "307-B5");

        // 3. Progress table where colspan=2 Tiết has total_periods=45 in col 5 and range="7 - 9" in col 6
        let progress_html = r#"
            <table><tbody>
                <tr>
                    <td>1</td><td>BAIB40602</td><td>Thanh toán quốc tế</td><td>3</td>
                    <td>Thứ 3</td><td>45</td><td>7 - 9</td><td>Lý thuyết</td>
                    <td>234-A4</td><td>01</td><td>12:55</td><td></td><td></td>
                    <td>19/01/2027</td><td>16/02/2027</td><td>Nguyễn Huyền Linh</td>
                </tr>
            </tbody></table>
        "#;
        let (courses, _) =
            sv_portal::parse_schedule_and_exams_from_progress_html(progress_html, 0, "2251060099");
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0].timetables[0].start_hour, 7);
        assert_eq!(courses[0].timetables[0].end_hour, 9);
    }
}

