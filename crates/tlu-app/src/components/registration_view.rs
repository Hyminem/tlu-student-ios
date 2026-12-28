use dioxus::prelude::*;
use tlu_core::{
    day_of_week_label, detect_conflicts_against_enrolled, detect_conflicts_against_selected,
    phase_split_week, session_phase, sessions_for_registration_classes, RegistrationClass,
    ScheduleConflict,
};

use crate::components::icons::{
    GeminiSparkle, IconAlert, IconBookmark, IconRegister, IconSearch,
};
use crate::components::week_grid::{entry_has_conflict, GridEntry, GridKind, WeekGrid};
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegFilter {
    All,
    Pinned,
    Selected,
    Available,
}

#[component]
pub fn RegistrationView() -> Element {
    let state = use_context::<AppState>();
    let mut search = use_signal(String::new);
    let mut filter = use_signal(|| RegFilter::All);
    let mut show_planned = use_signal(|| true);
    let mut planned_selected = use_signal(|| Option::<GridEntry>::None);

    let semesters = state.semesters.read().clone();
    let selected_period_id = *state.selected_reg_period_id.read();
    let reg_data = state.registration.read().clone();
    let enrolled_courses = state.courses.read().clone();
    let loading = *state.loading.read();

    let pinned_list = state.pinned_courses.read().clone();
    let hunt_running = *state.hunt_running.read();
    let hunt_status = state.hunt_status.read().clone();
    let hunt_logs = state.hunt_logs.read().clone();
    let cache_label = state.reg_cache_label.read().clone();
    let from_cache = *state.reg_from_offline_cache.read();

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

    // Conflict baseline includes both already-registered and pinned classes
    let mut conflict_baseline: Vec<&RegistrationClass> = selected_classes.iter().collect();
    for p in &pinned_list {
        if !conflict_baseline.iter().any(|x| x.id == p.class.id) {
            conflict_baseline.push(&p.class);
        }
    }

    let pinned_credits: u32 = pinned_list.iter().map(|p| p.class.credits as u32).sum();
    let total_selected_credits: u32 = selected_classes.iter().map(|c| c.credits as u32).sum();

    let hours = state.course_hours.read().clone();
    let pinned_only: Vec<RegistrationClass> = pinned_list
        .iter()
        .filter(|p| !selected_classes.iter().any(|c| c.id == p.class.id))
        .map(|p| p.class.clone())
        .collect();
    let planned_entries: Vec<GridEntry> =
        sessions_for_registration_classes(&selected_classes, &hours, None)
            .into_iter()
            .map(|session| GridEntry { session, kind: GridKind::Registered })
            .chain(
                sessions_for_registration_classes(&pinned_only, &hours, None)
                    .into_iter()
                    .map(|session| GridEntry { session, kind: GridKind::Pinned }),
            )
            .collect();
    let planned_conflicts = planned_entries
        .iter()
        .filter(|e| entry_has_conflict(e, &planned_entries))
        .count();
    let show_planned_now = *show_planned.read();
    let planned_split = {
        let all: Vec<_> = planned_entries.iter().map(|e| e.session.clone()).collect();
        phase_split_week(&all)
    };

    rsx! {
        // ====================================================================
        // Danh sách môn đã ghim + 1 chạm Săn môn tự động tối ưu (Zero-config)
        // ====================================================================
        div { class: "gm-hero", style: "padding: 18px;",
            div { class: "row",
                div {
                    div { class: "gm-hero-eyebrow",
                        GeminiSparkle { size: 15 }
                        "Danh sách ghim & Săn môn tự động"
                    }
                    div { class: "muted", style: "font-size: 12.5px; margin-top: 4px;",
                        if pinned_list.is_empty() {
                            "Ghim sẵn các lớp mở từ hôm trước để săn môn ngay khi mở cổng."
                        } else {
                            "Đã ghim {pinned_list.len()} lớp ({pinned_credits} TC) • tự chọn server nhanh & chống nghẽn"
                        }
                    }
                }
                if hunt_running {
                    span { class: "pill pill-green", "Đang săn" }
                } else if !pinned_list.is_empty() {
                    span { class: "pill pill-blue", "{pinned_list.len()} môn" }
                }
            }

            if from_cache {
                div { class: "banner banner-info", style: "margin-top: 10px; font-size: 12.5px;",
                    "Cổng trường đang nghẽn — app đang dùng danh sách lưu offline"
                    if let Some(ref lbl) = cache_label {
                        " ({lbl})"
                    }
                    " để săn trực tiếp."
                }
            }

            if !pinned_list.is_empty() {
                div { class: "row-wrap", style: "margin-top: 12px;",
                    for p in &pinned_list {
                        {
                            let pid = p.class.id;
                            let pcode = if !p.class.display_code.is_empty() {
                                &p.class.display_code
                            } else {
                                &p.class.code
                            };
                            rsx! {
                                button {
                                    key: "pin-{pid}",
                                    class: "pill pill-blue",
                                    style: "border: none; cursor: pointer;",
                                    onclick: move |_| state.unpin_class_by_id(pid),
                                    "{p.class.subject_name} ({pcode}) ✕"
                                }
                            }
                        }
                    }
                }
            }

            button {
                class: if hunt_running { "btn-secondary" } else { "btn-primary" },
                disabled: !hunt_running && pinned_list.is_empty(),
                style: if hunt_running {
                    "margin-top: 14px; color: var(--red); border-color: var(--red-soft); background: var(--red-soft);"
                } else {
                    "margin-top: 14px;"
                },
                onclick: move |_| {
                    spawn(async move {
                        state.start_or_stop_auto_hunt().await;
                    });
                },
                if hunt_running {
                    "Dừng săn môn"
                } else {
                    "Bắt đầu săn môn ({pinned_list.len()} lớp đã ghim)"
                }
            }

            if let Some(ref status_line) = hunt_status {
                div { class: "muted", style: "margin-top: 10px; font-size: 12.5px; color: var(--text-2);",
                    "{status_line}"
                }
            }

            if !hunt_logs.is_empty() {
                div {
                    style: "margin-top: 8px; background: var(--bg); border: 1px solid var(--border); border-radius: 14px; padding: 10px 12px; max-height: 112px; overflow-y: auto; font-size: 11.5px; color: var(--text-2); display: flex; flex-direction: column; gap: 4px;",
                    for (idx, line) in hunt_logs.iter().enumerate() {
                        div { key: "hlog-{idx}", "{line}" }
                    }
                }
            }
        }

        // ====================================================================
        // TKB tuần dự kiến: lớp đã đăng ký + lớp đã ghim trên cùng 1 lưới tuần
        // ====================================================================
        if !planned_entries.is_empty() {
            div { class: "row", style: "padding: 0 4px;",
                span { class: "section-label", style: "padding: 0;", "TKB tuần dự kiến" }
                button {
                    class: "chip",
                    style: "padding: 5px 11px; font-size: 12px;",
                    onclick: move |_| {
                        let v = *show_planned.read();
                        show_planned.set(!v);
                    },
                    if show_planned_now { "Ẩn lưới" } else { "Xem lưới" }
                }
            }
            if show_planned_now {
                if planned_conflicts > 0 {
                    div { class: "banner banner-error", style: "font-size: 12.5px;",
                        IconAlert { size: 15 }
                        span { "Có {planned_conflicts} buổi bị trùng lịch (ô màu đỏ) — hãy đổi lớp khác trước khi săn." }
                    }
                }
                if let Some(sel) = planned_selected.read().clone() {
                    div { class: "card", style: "background: var(--surface-2);",
                        div { class: "row",
                            div { style: "font-weight: 600; font-size: 15px;", "{sel.session.subject_name}" }
                            button {
                                class: "chip",
                                style: "padding: 4px 10px; font-size: 12px;",
                                onclick: move |_| planned_selected.set(None),
                                "Đóng"
                            }
                        }
                        div { class: "muted", style: "margin-top: 6px;",
                            if sel.kind == GridKind::Pinned { "Đã ghim • " } else { "Đã đăng ký • " }
                            "{session_phase(&sel.session, planned_split).label()} • "
                            "{day_of_week_label(sel.session.day_of_week)} • Tiết {sel.session.start_period}–{sel.session.end_period} ({sel.session.start_time} – {sel.session.end_time})"
                        }
                        div { class: "muted", style: "margin-top: 2px;",
                            "Phòng {sel.session.room} • Lớp {sel.session.class_code} • Tuần {sel.session.from_week}–{sel.session.to_week}"
                        }
                        if !sel.session.lecturer.is_empty() {
                            div { class: "muted", style: "margin-top: 2px;", "Giảng viên: {sel.session.lecturer}" }
                        }
                    }
                }
                WeekGrid {
                    entries: planned_entries.clone(),
                    highlight_day: None,
                    split_week: planned_split,
                    on_select: move |e: GridEntry| planned_selected.set(Some(e)),
                }
                div { class: "grid-legend",
                    span { span { class: "sw ph-1" } "Giai đoạn 1" }
                    span { span { class: "sw ph-2" } "Giai đoạn 2" }
                    span { span { class: "sw ph-all" } "Cả kỳ" }
                    span { span { class: "sw pinned" } "Đã ghim" }
                    span { span { class: "sw conflict" } "Trùng lịch" }
                }
            }
        }

        // Summary bar
        div { class: "row", style: "padding: 0 4px;",
            span { class: "section-label", style: "padding: 0;", "Các lớp học phần mở" }
            span { class: "pill pill-blue",
                "Đã ĐK: {selected_classes.len()} môn • {total_selected_credits} TC"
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

        div { class: "gm-search-bar",
            span { style: "color: var(--text-muted); display: inline-flex;",
                IconSearch { size: 18 }
            }
            input {
                class: "gm-search-input",
                r#type: "search",
                placeholder: "Tìm tên môn học hoặc mã lớp để ghim...",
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
                class: if active_filter == RegFilter::Pinned { "chip active" } else { "chip" },
                onclick: move |_| filter.set(RegFilter::Pinned),
                "Đã ghim ({pinned_list.len()})"
            }
            button {
                class: if active_filter == RegFilter::Selected { "chip active" } else { "chip" },
                onclick: move |_| filter.set(RegFilter::Selected),
                "Đã ĐK ({selected_classes.len()})"
            }
            button {
                class: if active_filter == RegFilter::Available { "chip active" } else { "chip" },
                onclick: move |_| filter.set(RegFilter::Available),
                "Còn chỗ"
            }
        }

        match reg_data {
            None => rsx! {
                div { class: "card empty-state",
                    IconRegister { size: 32 }
                    div { style: "font-weight: 600; color: var(--text); font-size: 16px;",
                        "Chưa có danh sách lớp mở"
                    }
                    div { class: "muted",
                        "Khi trường mở xem danh sách lớp từ hôm trước, mở tab này để ghim sẵn các môn cần săn."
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
                                let is_pinned = pinned_list.iter().any(|p| p.class.id == cls.id);
                                let matches_filter = match active_filter {
                                    RegFilter::All => true,
                                    RegFilter::Pinned => is_pinned,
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
                                                detect_conflicts_against_selected(cls, &conflict_baseline);
                                            for c in detect_conflicts_against_enrolled(cls, &enrolled_courses) {
                                                if !conflicts.iter().any(|x| x.conflicting_subject == c.conflicting_subject && x.day_of_week == c.day_of_week && x.overlap_start_period == c.overlap_start_period) {
                                                    conflicts.push(c);
                                                }
                                            }
                                            let has_conflict = !conflicts.is_empty() || cls.is_overlap_server;
                                            let cls_id = cls.id;
                                            let cls_clone = cls.clone();
                                            let is_selected = cls.is_selected;
                                            let is_full = cls.is_full;
                                            let is_pinned = pinned_list.iter().any(|p| p.class.id == cls_id);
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

                                                        div { class: "row-wrap", style: "justify-content: flex-end;",
                                                            if !is_selected {
                                                                button {
                                                                    class: if is_pinned { "chip active" } else { "chip" },
                                                                    style: "padding: 7px 12px; font-size: 12.5px; display: inline-flex; align-items: center; gap: 5px;",
                                                                    onclick: move |_| state.toggle_pin_class(selected_period_id, cls_clone.clone()),
                                                                    IconBookmark { size: 13, filled: is_pinned }
                                                                    if is_pinned { "Đã ghim" } else { "Ghim" }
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
                                                            } else if !is_full {
                                                                button {
                                                                    class: "btn-sm register",
                                                                    disabled: loading,
                                                                    onclick: move |_| {
                                                                        spawn(async move {
                                                                            state.toggle_register_class(cls_id, false).await;
                                                                        });
                                                                    },
                                                                    "ĐK ngay"
                                                                }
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
