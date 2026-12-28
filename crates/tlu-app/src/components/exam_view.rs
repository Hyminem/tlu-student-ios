use dioxus::prelude::*;
use tlu_core::{epoch_ms_to_vn_date, format_vn_date, today_vn};

use crate::state::AppState;

#[component]
pub fn ExamView() -> Element {
    let state = use_context::<AppState>();

    let semesters = state.semesters.read().clone();
    let sem_id = *state.selected_semester_id.read();
    let periods = state.exam_periods.read().clone();
    let period_id = *state.selected_exam_period_id.read();
    let round = *state.selected_exam_round.read();
    let rooms = state.exam_rooms.read().clone();
    let today = today_vn();

    rsx! {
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

        if !periods.is_empty() {
            select {
                class: "select",
                value: "{period_id}",
                onchange: move |e| {
                    if let Ok(pid) = e.value().parse::<i64>() {
                        spawn(async move {
                            state.load_exam_rooms(pid, round).await;
                        });
                    }
                },
                for p in &periods {
                    option {
                        key: "{p.id}",
                        value: "{p.id}",
                        selected: p.id == period_id,
                        "{p.name}"
                    }
                }
            }
        }

        // Round toggle (Lần 1 / Lần 2)
        div { class: "segmented",
            button {
                class: if round == 1 { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| {
                    spawn(async move {
                        state.load_exam_rooms(period_id, 1).await;
                    });
                },
                "Thi lần 1"
            }
            button {
                class: if round == 2 { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| {
                    spawn(async move {
                        state.load_exam_rooms(period_id, 2).await;
                    });
                },
                "Thi lần 2"
            }
        }

        if rooms.is_empty() {
            div { class: "card empty-state",
                div { style: "font-size: 32px; margin-bottom: 8px;", "📝" }
                div { style: "font-weight: 700; color: var(--text);", "Chưa có lịch thi" }
                div { class: "muted", style: "margin-top: 4px;",
                    "Không tìm thấy phòng thi cho học kỳ / đợt thi đã chọn."
                }
            }
        } else {
            for exam in &rooms {
                {
                    let date_str = format_vn_date(exam.exam_date);
                    let (badge_cls, badge_txt) = match epoch_ms_to_vn_date(exam.exam_date) {
                        Some(d) => {
                            let diff = (d - today).num_days();
                            if diff == 0 {
                                ("pill pill-red", "Thi hôm nay!".to_string())
                            } else if diff > 0 && diff <= 3 {
                                ("pill pill-amber", format!("Còn {diff} ngày"))
                            } else if diff > 3 {
                                ("pill pill-blue", format!("Còn {diff} ngày"))
                            } else {
                                ("pill pill-gray", "Đã thi".to_string())
                            }
                        }
                        None => ("pill pill-gray", "Chưa có ngày".to_string()),
                    };

                    let room_display = if !exam.room_name.is_empty() {
                        if !exam.building_name.is_empty() && !exam.room_name.contains(&exam.building_name) {
                            format!("{} ({})", exam.room_name, exam.building_name)
                        } else {
                            exam.room_name.clone()
                        }
                    } else if !exam.room_code.is_empty() {
                        exam.room_code.clone()
                    } else {
                        "Chưa xếp phòng".to_string()
                    };

                    rsx! {
                        div { key: "{exam.id}-{exam.exam_code}", class: "card",
                            div { class: "row",
                                span { class: "{badge_cls}", "{badge_txt}" }
                                if !exam.exam_code.is_empty() {
                                    span { class: "pill pill-green", "SBD: {exam.exam_code}" }
                                }
                            }
                            div { style: "font-weight: 700; font-size: 16px; margin-top: 8px;",
                                "{exam.subject_name}"
                            }
                            div { class: "row-wrap", style: "margin-top: 8px;",
                                span { class: "pill pill-gray", "📅 {date_str}" }
                                if !exam.start_hour_string.is_empty() {
                                    span { class: "pill pill-gray", "⏰ {exam.start_hour_string}" }
                                }
                                span { class: "pill pill-blue", "📍 {room_display}" }
                            }
                            if !exam.exam_method.is_empty() {
                                div { class: "muted", style: "margin-top: 6px;",
                                    "Hình thức: {exam.exam_method}"
                                }
                            }
                            if !exam.notes.is_empty() {
                                div { class: "muted", style: "margin-top: 2px; color: var(--amber);",
                                    "Lưu ý: {exam.notes}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
