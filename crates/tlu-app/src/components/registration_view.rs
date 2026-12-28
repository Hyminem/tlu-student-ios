use dioxus::prelude::*;
use tlu_core::{
    day_of_week_label, detect_conflicts_against_enrolled, detect_conflicts_against_selected,
    RegistrationClass, ScheduleConflict,
};

use crate::components::icons::{GeminiSparkle, IconAlert, IconRegister, IconSearch};
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegFilter {
    All,
    Selected,
    Available,
}

#[component]
pub fn RegistrationView() -> Element {
    let state = use_context::<AppState>();
    let mut search = use_signal(String::new);
    let mut filter = use_signal(|| RegFilter::All);

    let semesters = state.semesters.read().clone();
    let selected_period_id = *state.selected_reg_period_id.read();
    let reg_data = state.registration.read().clone();
    let enrolled_courses = state.courses.read().clone();
    let loading = *state.loading.read();

    let all_periods: Vec<(i64, String)> = semesters
        .iter()
        .flat_map(|s| {
            s.register_periods
                .iter()
                .map(move |p| (p.id, format!("{} — {}", p.name, s.semester_name)))
        })
        .collect();

    let query = search.read().trim().to_lowercase();
    let active_filter = *filter.read();

    let selected_classes: Vec<RegistrationClass> = reg_data
        .as_ref()
        .map(|d| {
            d.subjects
                .iter()
                .flat_map(|s| s.classes.iter())
                .filter(|c| c.is_selected)
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let selected_refs: Vec<&RegistrationClass> = selected_classes.iter().collect();
    let total_selected_credits: u32 = selected_classes.iter().map(|c| c.credits as u32).sum();

    rsx! {
        div { class: "card",
            div { class: "row",
                div {
                    div { class: "row-start",
                        GeminiSparkle { size: 16 }
                        span { style: "font-weight: 600; font-size: 15px;", "Đăng ký học phần" }
                    }
                    div { class: "muted", style: "margin-top: 3px; font-size: 12.5px;",
                        "Tự động cảnh báo trùng thứ, tiết & tuần học"
                    }
                }
                span { class: "pill pill-blue",
                    "{selected_classes.len()} môn • {total_selected_credits} TC"
                }
            }
        }

        if !all_periods.is_empty() {
            div { class: "select-wrap",
                select {
                    class: "select",
                    value: "{selected_period_id}",
                    onchange: move |e| {
                        if let Ok(pid) = e.value().parse::<i64>() {
                            spawn(async move {
                                state.load_registration_for_period(pid).await;
                            });
                        }
                    },
                    for (pid, label) in &all_periods {
                        option {
                            key: "{pid}",
                            value: "{pid}",
                            selected: *pid == selected_period_id,
                            "{label}"
                        }
                    }
                }
            }
        }

        // Gemini Prompt-bar style Search
        div { class: "gm-search-bar",
            span { style: "color: var(--text-muted); display: inline-flex;",
                IconSearch { size: 18 }
            }
            input {
                class: "gm-search-input",
                r#type: "search",
                placeholder: "Tìm tên môn học hoặc mã lớp...",
                value: "{search}",
                oninput: move |e| search.set(e.value()),
            }
        }

        div { class: "chip-scroll",
            button {
                class: if active_filter == RegFilter::All { "chip active" } else { "chip" },
                onclick: move |_| filter.set(RegFilter::All),
                "Tất cả"
            }
            button {
                class: if active_filter == RegFilter::Selected { "chip active" } else { "chip" },
                onclick: move |_| filter.set(RegFilter::Selected),
                "Đã chọn ({selected_classes.len()})"
            }
            button {
                class: if active_filter == RegFilter::Available { "chip active" } else { "chip" },
                onclick: move |_| filter.set(RegFilter::Available),
                "Còn chỗ trống"
            }
        }

        match reg_data {
            None => rsx! {
                div { class: "card empty-state",
                    IconRegister { size: 32 }
                    div { style: "font-weight: 600; color: var(--text); font-size: 16px;",
                        "Chưa có đợt đăng ký đang mở"
                    }
                    div { class: "muted",
                        "Chọn đợt đăng ký khác ở danh sách trên hoặc nhấn Tải lại khi cổng mở."
                    }
                }
            },
            Some(data) => rsx! {
                for subject in &data.subjects {
                    {
                        let filtered_classes: Vec<&RegistrationClass> = subject
                            .classes
                            .iter()
                            .filter(|cls| {
                                let matches_query = query.is_empty()
                                    || subject.subject_name.to_lowercase().contains(&query)
                                    || cls.code.to_lowercase().contains(&query)
                                    || cls.display_code.to_lowercase().contains(&query);
                                let matches_filter = match active_filter {
                                    RegFilter::All => true,
                                    RegFilter::Selected => cls.is_selected,
                                    RegFilter::Available => !cls.is_full && !cls.is_selected,
                                };
                                matches_query && matches_filter
                            })
                            .collect();

                        if filtered_classes.is_empty() {
                            rsx! {}
                        } else {
                            rsx! {
                                div { key: "{subject.subject_name}", class: "card",
                                    div { class: "row",
                                        div { style: "font-weight: 600; font-size: 15.5px; letter-spacing: -0.2px;",
                                            "{subject.subject_name}"
                                        }
                                        span { class: "pill pill-gray", "{subject.credits} TC" }
                                    }

                                    for cls in filtered_classes {
                                        {
                                            let mut conflicts: Vec<ScheduleConflict> =
                                                detect_conflicts_against_selected(cls, &selected_refs);
                                            for c in detect_conflicts_against_enrolled(cls, &enrolled_courses) {
                                                if !conflicts.iter().any(|x| x.conflicting_subject == c.conflicting_subject && x.day_of_week == c.day_of_week && x.overlap_start_period == c.overlap_start_period) {
                                                    conflicts.push(c);
                                                }
                                            }
                                            let has_conflict = !conflicts.is_empty() || cls.is_overlap_server;
                                            let cls_id = cls.id;
                                            let is_selected = cls.is_selected;
                                            let is_full = cls.is_full;
                                            let label_code = if !cls.display_code.is_empty() {
                                                &cls.display_code
                                            } else {
                                                &cls.code
                                            };

                                            rsx! {
                                                div {
                                                    key: "{cls.id}",
                                                    class: "divider-item",
                                                    div { class: "row",
                                                        div { style: "min-width: 0; flex: 1;",
                                                            div { style: "font-weight: 600; font-size: 14px;",
                                                                "{label_code}"
                                                            }
                                                            div { class: "row-wrap", style: "margin-top: 6px;",
                                                                if is_selected {
                                                                    span { class: "pill pill-green", "Đã đăng ký" }
                                                                } else if is_full {
                                                                    span { class: "pill pill-red", "Đầy lớp" }
                                                                } else {
                                                                    span { class: "pill pill-blue",
                                                                        "Còn {cls.remaining_slots()} chỗ"
                                                                    }
                                                                }
                                                                span { class: "pill pill-gray",
                                                                    "{cls.number_student}/{cls.max_student} SV"
                                                                }
                                                                if has_conflict && !is_selected {
                                                                    span { class: "pill pill-red",
                                                                        IconAlert { size: 12 }
                                                                        "Trùng lịch"
                                                                    }
                                                                }
                                                            }
                                                        }

                                                        if is_selected {
                                                            button {
                                                                class: "btn-sm cancel",
                                                                disabled: loading,
                                                                onclick: move |_| {
                                                                    spawn(async move {
                                                                        state.toggle_register_class(cls_id, true).await;
                                                                    });
                                                                },
                                                                "Hủy"
                                                            }
                                                        } else {
                                                            button {
                                                                class: if is_full { "btn-sm disabled" } else { "btn-sm register" },
                                                                disabled: loading || is_full,
                                                                onclick: move |_| {
                                                                    spawn(async move {
                                                                        state.toggle_register_class(cls_id, false).await;
                                                                    });
                                                                },
                                                                if is_full { "Hết chỗ" } else { "Đăng ký" }
                                                            }
                                                        }
                                                    }

                                                    for slot in &cls.timetables {
                                                        div { class: "muted", style: "margin-top: 6px; font-size: 12.5px;",
                                                            "{day_of_week_label(slot.day_of_week)} • Tiết {slot.start_hour}–{slot.end_hour} (Tuần {slot.from_week}–{slot.to_week}) • {slot.full_room()}"
                                                            if !slot.teacher_name.is_empty() {
                                                                " • {slot.teacher_name}"
                                                            }
                                                        }
                                                    }

                                                    if has_conflict && !is_selected {
                                                        div { class: "conflict-box",
                                                            if conflicts.is_empty() {
                                                                div { class: "row-start",
                                                                    IconAlert { size: 14 }
                                                                    span { "Hệ thống TLU báo trùng lịch với môn đã chọn." }
                                                                }
                                                            } else {
                                                                for cf in &conflicts {
                                                                    div { class: "row-start",
                                                                        IconAlert { size: 14 }
                                                                        span { "{cf.describe()}" }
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
                }
            },
        }
    }
}
