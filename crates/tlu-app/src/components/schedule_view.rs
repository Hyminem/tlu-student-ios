use dioxus::prelude::*;
use tlu_core::{
    academic_week_for_date, day_of_week_label, day_of_week_short, max_semester_week,
    sessions_for_date, sessions_for_registration_classes, sessions_for_week, today_vn,
    week_date_range, weekday_to_tlu_day, session_phase, RegistrationClass, ScheduleSession,
};

use crate::components::icons::{
    IconCalendar, IconChevronLeft, IconChevronRight, IconPin,
};
use crate::components::week_grid::{GridEntry, GridKind, WeekGrid};
use crate::state::{AppState, ScheduleMode};

#[component]
pub fn ScheduleView() -> Element {
    let mut state = use_context::<AppState>();
    let mut selected_session = use_signal(|| Option::<ScheduleSession>::None);

    let semesters = state.semesters.read().clone();
    let sem_id = *state.selected_semester_id.read();
    let mode = *state.schedule_mode.read();
    let week = *state.selected_week.read();
    let courses = state.courses.read().clone();
    let hours = state.course_hours.read().clone();
    let user = state.user.read().clone();

    let current_sem = semesters.iter().find(|s| s.id == sem_id).cloned();
    let max_week = max_semester_week(&courses);
    // Mốc chia giai đoạn: nửa đầu học kỳ = GĐ1, nửa sau = GĐ2
    let split_week: u8 = max_week.div_ceil(2);
    let today = today_vn();
    let today_tlu_day = weekday_to_tlu_day(today);

    let first_name = user
        .as_ref()
        .and_then(|u| u.full_name.split_whitespace().last())
        .unwrap_or("bạn");

    let today_sessions = current_sem
        .as_ref()
        .map(|s| sessions_for_date(&courses, &hours, s, today))
        .unwrap_or_default();
    let week_sessions = sessions_for_week(&courses, &hours, week);

    // Lớp đã ghim ở tab Đăng ký học → hiện chồng lên Lưới tuần của học kỳ tương ứng
    let pinned = state.pinned_courses.read().clone();
    let pinned_classes: Vec<RegistrationClass> = pinned
        .iter()
        .filter(|p| {
            let owner = semesters
                .iter()
                .find(|s| s.register_periods.iter().any(|rp| rp.id == p.period_id));
            match owner {
                Some(s) => s.id == sem_id,
                None => true,
            }
        })
        .filter(|p| !courses.iter().any(|c| c.id == p.class.id))
        .map(|p| p.class.clone())
        .collect();
    let pinned_ids: Vec<i64> = pinned_classes.iter().map(|c| c.id).collect();
    let pinned_week_sessions = sessions_for_registration_classes(&pinned_classes, &hours, Some(week));
    let grid_entries: Vec<GridEntry> = week_sessions
        .iter()
        .cloned()
        .map(|session| GridEntry { session, kind: GridKind::Enrolled })
        .chain(
            pinned_week_sessions
                .iter()
                .cloned()
                .map(|session| GridEntry { session, kind: GridKind::Pinned }),
        )
        .collect();

    let week_range_label = current_sem
        .as_ref()
        .and_then(|s| week_date_range(s, week))
        .map(|(m, su)| format!("{} – {}", m.format("%d/%m"), su.format("%d/%m")))
        .unwrap_or_else(|| "Thời khóa biểu".to_string());

    rsx! {
        // Signature Gemini Greeting
        div { class: "gm-greeting",
            div { class: "gm-greeting-hi", "Xin chào, {first_name}" }
            div { class: "gm-greeting-sub",
                "{day_of_week_label(today_tlu_day)}, {today.format(\"%d/%m/%Y\")}"
                if let Some(ref sem) = current_sem {
                    " • Tuần {academic_week_for_date(sem, today)}"
                }
            }
        }

        // Semester selector
        if !semesters.is_empty() {
            div { class: "select-wrap",
                select {
                    class: "select",
                    value: "{sem_id}",
                    onchange: move |e| {
                        if let Ok(new_id) = e.value().parse::<i64>() {
                            spawn(async move {
                                state.switch_semester(new_id).await;
                            });
                        }
                    },
                    for sem in &semesters {
                        option {
                            key: "{sem.id}",
                            value: "{sem.id}",
                            selected: sem.id == sem_id,
                            "{sem.semester_name}"
                        }
                    }
                }
            }
        }

        // Mode toggle: Hôm nay | Lưới tuần
        div { class: "segmented",
            button {
                class: if mode == ScheduleMode::Today { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| state.schedule_mode.set(ScheduleMode::Today),
                "Hôm nay ({today_sessions.len()})"
            }
            button {
                class: if mode == ScheduleMode::WeekGrid { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| state.schedule_mode.set(ScheduleMode::WeekGrid),
                "Lưới tuần"
            }
        }

        if mode == ScheduleMode::Today {
            if today_sessions.is_empty() {
                div { class: "card empty-state",
                    IconCalendar { size: 32 }
                    div { style: "font-weight: 600; color: var(--text); font-size: 16px;",
                        "Hôm nay không có lịch học"
                    }
                    div { class: "muted",
                        "Chuyển sang Lưới tuần để xem toàn bộ {courses.len()} môn trong kỳ."
                    }
                }
            } else {
                for s in &today_sessions {
                    div {
                        key: "{s.course_id}-{s.start_period}",
                        class: "card session-card",
                        div { class: "session-time-col",
                            span { class: "session-time-start", "{s.start_time}" }
                            span { class: "session-time-end", "{s.end_time}" }
                            span { class: "pill pill-blue", style: "margin-top: 6px; padding: 2px 7px; font-size: 11px;",
                                "T{s.start_period}–{s.end_period}"
                            }
                        }
                        div { class: "session-body",
                            div { class: "row",
                                div { style: "font-weight: 600; font-size: 15.5px; letter-spacing: -0.2px;",
                                    "{s.subject_name}"
                                }
                                span { class: "pill pill-gray", "{s.credits} TC" }
                            }
                            div { class: "row-wrap", style: "margin-top: 8px;",
                                span { class: "pill pill-green",
                                    IconPin { size: 12 }
                                    "{s.room}"
                                }
                                if !s.class_code.is_empty() {
                                    span { class: "pill pill-gray", "{s.class_code}" }
                                }
                            }
                            if !s.lecturer.is_empty() {
                                div { class: "muted", style: "margin-top: 6px; font-size: 12.5px;",
                                    "GV: {s.lecturer}"
                                }
                            }
                        }
                    }
                }
            }
        } else {
            // Week stepper
            div { class: "week-bar",
                button {
                    class: "week-nav-btn",
                    disabled: week <= 1,
                    onclick: move |_| {
                        if week > 1 {
                            state.selected_week.set(week - 1);
                        }
                    },
                    IconChevronLeft { size: 18 }
                }
                div { style: "text-align: center;",
                    div { style: "font-weight: 600; font-size: 15px;", "Tuần {week}" }
                    div { class: "muted", style: "font-size: 12px;", "{week_range_label}" }
                }
                div { class: "row-start",
                    if let Some(ref sem) = current_sem {
                        {
                            let cur_w = academic_week_for_date(sem, today);
                            rsx! {
                                button {
                                    class: "chip",
                                    style: "padding: 6px 11px; font-size: 12px;",
                                    onclick: move |_| state.selected_week.set(cur_w),
                                    "Tuần nay"
                                }
                            }
                        }
                    }
                    button {
                        class: "week-nav-btn",
                        disabled: week >= max_week,
                        onclick: move |_| {
                            if week < max_week {
                                state.selected_week.set(week + 1);
                            }
                        },
                        IconChevronRight { size: 18 }
                    }
                }
            }

            if let Some(sel) = selected_session.read().clone() {
                div { class: "card", style: "background: var(--surface-2);",
                    div { class: "row",
                        div { style: "font-weight: 600; font-size: 15px;",
                            if pinned_ids.contains(&sel.course_id) {
                                span { class: "pill pill-blue", style: "margin-right: 6px; font-size: 11px;", "Đã ghim" }
                            }
                            "{sel.subject_name}"
                        }
                        button {
                            class: "chip",
                            style: "padding: 4px 10px; font-size: 12px;",
                            onclick: move |_| selected_session.set(None),
                            "Đóng"
                        }
                    }
                    div { class: "muted", style: "margin-top: 6px;",
                        "{session_phase(&sel, split_week).label()} • {day_of_week_label(sel.day_of_week)} • Tiết {sel.start_period}–{sel.end_period} ({sel.start_time} – {sel.end_time})"
                    }
                    div { class: "muted", style: "margin-top: 2px;",
                        "Phòng {sel.room} • Lớp {sel.class_code} • Tuần {sel.from_week}–{sel.to_week}"
                    }
                    if !sel.lecturer.is_empty() {
                        div { class: "muted", style: "margin-top: 2px;", "Giảng viên: {sel.lecturer}" }
                    }
                }
            }

            WeekGrid {
                entries: grid_entries.clone(),
                highlight_day: Some(today_tlu_day),
                split_week: split_week,
                on_select: move |e: GridEntry| selected_session.set(Some(e.session)),
            }
            div { class: "grid-legend",
                span { span { class: "sw ph-1" } "Giai đoạn 1 (tuần 1–{split_week})" }
                span { span { class: "sw ph-2" } "Giai đoạn 2 (tuần {split_week + 1}–{max_week})" }
                span { span { class: "sw ph-all" } "Cả kỳ" }
                if !pinned_week_sessions.is_empty() {
                    span { span { class: "sw pinned" } "Đã ghim ({pinned_week_sessions.len()})" }
                    span { span { class: "sw conflict" } "Trùng lịch" }
                }
            }

            if !week_sessions.is_empty() {
                div { class: "section-label",
                    "Chi tiết tuần {week} ({week_sessions.len()} buổi)"
                }
                for s in &week_sessions {
                    div {
                        key: "list-{s.course_id}-{s.day_of_week}-{s.start_period}",
                        class: "card session-card",
                        div { class: "session-time-col",
                            span { class: "session-time-start", "{day_of_week_short(s.day_of_week)}" }
                            span { class: "session-time-end", "T{s.start_period}–{s.end_period}" }
                            span { class: "session-time-end", "{s.start_time}" }
                        }
                        div { class: "session-body",
                            div { style: "font-weight: 600; font-size: 15px;", "{s.subject_name}" }
                            div { class: "row-wrap", style: "margin-top: 6px;",
                                span { class: "pill pill-blue",
                                    IconPin { size: 12 }
                                    "{s.room}"
                                }
                                if !s.class_code.is_empty() {
                                    span { class: "pill pill-gray", "{s.class_code}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
