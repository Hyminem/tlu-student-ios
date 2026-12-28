use dioxus::prelude::*;
use tlu_core::{
    academic_week_for_date, day_of_week_label, day_of_week_short, max_semester_week,
    sessions_for_date, sessions_for_week, today_vn, week_date_range, weekday_to_tlu_day,
    ScheduleSession,
};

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

    let current_sem = semesters.iter().find(|s| s.id == sem_id).cloned();
    let max_week = max_semester_week(&courses);
    let today = today_vn();
    let today_tlu_day = weekday_to_tlu_day(today);

    let today_sessions = current_sem
        .as_ref()
        .map(|s| sessions_for_date(&courses, &hours, s, today))
        .unwrap_or_default();
    let week_sessions = sessions_for_week(&courses, &hours, week);

    let week_range_label = current_sem
        .as_ref()
        .and_then(|s| week_date_range(s, week))
        .map(|(m, su)| format!("{} – {}", m.format("%d/%m"), su.format("%d/%m")))
        .unwrap_or_else(|| "Thời khóa biểu".to_string());

    rsx! {
        // Semester picker
        if !semesters.is_empty() {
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
            div { class: "card",
                div { class: "row",
                    div {
                        div { style: "font-weight: 700; font-size: 16px;",
                            "{day_of_week_label(today_tlu_day)}, {today.format(\"%d/%m/%Y\")}"
                        }
                        if let Some(ref sem) = current_sem {
                            div { class: "muted",
                                "Tuần học thứ {academic_week_for_date(sem, today)} • {courses.len()} môn trong kỳ"
                            }
                        }
                    }
                    span { class: "pill pill-blue", "{today_sessions.len()} ca học" }
                }
            }

            if today_sessions.is_empty() {
                div { class: "card empty-state",
                    div { style: "font-size: 32px; margin-bottom: 8px;", "☀️" }
                    div { style: "font-weight: 700; color: var(--text);", "Hôm nay không có lịch học" }
                    div { class: "muted", style: "margin-top: 4px;",
                        "Chuyển sang \"Lưới tuần\" để xem toàn bộ thời khóa biểu."
                    }
                }
            } else {
                for s in &today_sessions {
                    div {
                        key: "{s.course_id}-{s.start_period}",
                        class: "card",
                        div { class: "row",
                            span { class: "pill pill-blue",
                                "Tiết {s.start_period}–{s.end_period} • {s.start_time} – {s.end_time}"
                            }
                            span { class: "pill pill-gray", "{s.credits} TC" }
                        }
                        div { style: "font-weight: 700; font-size: 16px; margin-top: 8px;",
                            "{s.subject_name}"
                        }
                        div { class: "row-wrap", style: "margin-top: 8px;",
                            span { class: "pill pill-green", "📍 {s.room}" }
                            if !s.class_code.is_empty() {
                                span { class: "pill pill-gray", "{s.class_code}" }
                            }
                        }
                        if !s.lecturer.is_empty() {
                            div { class: "muted", style: "margin-top: 6px;",
                                "GV: {s.lecturer}"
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
                    "‹"
                }
                div { style: "text-align: center;",
                    div { style: "font-weight: 700; font-size: 15px;", "Tuần {week}" }
                    div { class: "muted", style: "font-size: 12px;", "{week_range_label}" }
                }
                div { class: "row",
                    if let Some(ref sem) = current_sem {
                        {
                            let cur_w = academic_week_for_date(sem, today);
                            rsx! {
                                button {
                                    class: "icon-btn",
                                    style: "font-size: 11px; padding: 6px 8px;",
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
                        "›"
                    }
                }
            }

            // Detail banner when a block is tapped
            if let Some(sel) = selected_session.read().clone() {
                div { class: "card", style: "border-left: 4px solid var(--accent);",
                    div { class: "row",
                        div { style: "font-weight: 700;", "{sel.subject_name}" }
                        button {
                            class: "icon-btn",
                            style: "padding: 3px 8px; font-size: 12px;",
                            onclick: move |_| selected_session.set(None),
                            "Đóng"
                        }
                    }
                    div { class: "muted", style: "margin-top: 4px;",
                        "{day_of_week_label(sel.day_of_week)} • Tiết {sel.start_period}–{sel.end_period} ({sel.start_time} – {sel.end_time})"
                    }
                    div { class: "muted", style: "margin-top: 2px;",
                        "Phòng: {sel.room} • Lớp: {sel.class_code} • Tuần {sel.from_week}–{sel.to_week}"
                    }
                    if !sel.lecturer.is_empty() {
                        div { class: "muted", style: "margin-top: 2px;", "Giảng viên: {sel.lecturer}" }
                    }
                }
            }

            // Weekly grid (Mon..Sun x Periods 1..15)
            div { class: "grid-scroll",
                div { class: "timetable-grid",
                    // Header row
                    div { class: "grid-head", "Tiết" }
                    for day in 2u8..=8u8 {
                        div {
                            key: "head-{day}",
                            class: if day == today_tlu_day { "grid-head today" } else { "grid-head" },
                            "{day_of_week_short(day)}"
                        }
                    }

                    // Period rows 1..=15
                    for period in 1u8..=15u8 {
                        div { key: "p-{period}", class: "grid-period", "T{period}" }
                        for day in 2u8..=8u8 {
                            {
                                let matching = week_sessions.iter().find(|s| {
                                    s.day_of_week == day
                                        && period >= s.start_period
                                        && period <= s.end_period
                                });
                                rsx! {
                                    div { key: "c-{period}-{day}", class: "grid-cell",
                                        if let Some(sess) = matching {
                                            if sess.start_period == period {
                                                {
                                                    let sess_clone = sess.clone();
                                                    let span = sess.period_span() as i32;
                                                    let height_px = span * 46 - 4;
                                                    let color_cls = format!("grid-block c-{}", sess.color_index);
                                                    rsx! {
                                                        div {
                                                            class: "{color_cls}",
                                                            style: "position: relative; z-index: 2; height: {height_px}px; cursor: pointer;",
                                                            onclick: move |_| selected_session.set(Some(sess_clone.clone())),
                                                            div { style: "overflow: hidden; text-overflow: ellipsis;",
                                                                "{sess.subject_name}"
                                                            }
                                                            div { style: "opacity: 0.9; font-size: 10px;",
                                                                "{sess.room}"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Also list all week sessions below for quick reading on narrow screens
            if !week_sessions.is_empty() {
                div { class: "muted", style: "font-weight: 700; margin-top: 4px;",
                    "Danh sách môn học tuần {week} ({week_sessions.len()} buổi)"
                }
                for s in &week_sessions {
                    div {
                        key: "list-{s.course_id}-{s.day_of_week}-{s.start_period}",
                        class: "card",
                        div { class: "row",
                            span { class: "pill pill-blue",
                                "{day_of_week_label(s.day_of_week)} • T{s.start_period}–{s.end_period}"
                            }
                            span { class: "muted", "{s.start_time} – {s.end_time}" }
                        }
                        div { style: "font-weight: 700; margin-top: 6px;", "{s.subject_name}" }
                        div { class: "muted", style: "margin-top: 2px;",
                            "📍 {s.room} • {s.class_code}"
                        }
                    }
                }
            }
        }
    }
}
