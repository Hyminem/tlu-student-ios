use dioxus::prelude::*;
use tlu_core::{
    class_phase, day_of_week_label, detect_conflicts_against_enrolled,
    detect_conflicts_against_selected, format_vn_date, is_default_class_for_student,
    max_semester_week, registration_split_week, session_phase, sessions_for_registration_classes,
    CourseHour, RegistrationClass, ScheduleConflict, StudyPhase, TimetableSlot,
};

use crate::components::icons::{
    GeminiSparkle, IconAlert, IconBookmark, IconChevronRight, IconRegister, IconSearch,
};
use crate::components::week_grid::{entry_has_conflict, GridEntry, GridKind, WeekGrid};
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegFilter {
    All,
    MyClass,
    NoConflict,
    Available,
    Pinned,
    Selected,
}

fn short_day_label(day: u8) -> &'static str {
    match day {
        2 => "T2",
        3 => "T3",
        4 => "T4",
        5 => "T5",
        6 => "T6",
        7 => "T7",
        8 => "CN",
        _ => "?",
    }
}

fn format_slot_clock_range(slot: &TimetableSlot, hours: &[CourseHour]) -> String {
    let start = hours
        .iter()
        .find(|h| h.index_number == slot.start_hour)
        .map(|h| h.start_string.as_str())
        .unwrap_or("");
    let end = hours
        .iter()
        .find(|h| h.index_number == slot.end_hour.max(slot.start_hour))
        .map(|h| h.end_string.as_str())
        .unwrap_or("");
    if !start.is_empty() && !end.is_empty() {
        format!("{start}–{end}")
    } else {
        String::new()
    }
}

fn format_slot_date_range(slot: &TimetableSlot) -> String {
    if slot.start_date > 0 {
        let d1 = format_vn_date(slot.start_date);
        if slot.end_date > 0 && slot.end_date != slot.start_date {
            let d2 = format_vn_date(slot.end_date);
            if d1 != d2 {
                return format!("{d1} – {d2}");
            }
        }
        return d1;
    }
    format!("Tuần {}–{}", slot.from_week, slot.to_week)
}

fn short_phase_label(phase: StudyPhase) -> &'static str {
    match phase {
        StudyPhase::Phase1 => "GĐ 1",
        StudyPhase::Phase2 => "GĐ 2",
        StudyPhase::FullSemester => "Cả kỳ",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhaseFilter {
    All,
    Phase1,
    Phase2,
}

impl PhaseFilter {
    fn matches(self, phase: StudyPhase) -> bool {
        match self {
            PhaseFilter::All => true,
            PhaseFilter::Phase1 => phase == StudyPhase::Phase1,
            PhaseFilter::Phase2 => phase == StudyPhase::Phase2,
        }
    }

    fn label(self) -> &'static str {
        match self {
            PhaseFilter::All => "Tất cả giai đoạn",
            PhaseFilter::Phase1 => "Giai đoạn 1",
            PhaseFilter::Phase2 => "Giai đoạn 2",
        }
    }
}

struct EvaluatedClass<'a> {
    cls: &'a RegistrationClass,
    conflicts: Vec<ScheduleConflict>,
    has_conflict: bool,
    is_pinned: bool,
    is_my_class: bool,
    phase: StudyPhase,
}

#[component]
pub fn RegistrationView() -> Element {
    let state = use_context::<AppState>();
    let mut search = use_signal(String::new);
    let mut filter = use_signal(|| RegFilter::All);
    let mut phase_filter = use_signal(|| PhaseFilter::All);
    let mut show_planned = use_signal(|| true);
    let mut planned_selected = use_signal(|| Option::<GridEntry>::None);
    let mut toggled_subjects = use_signal(Vec::<String>::new);
    let mut expand_all = use_signal(|| false);

    // Auto-load open classes once when RegistrationView has unloaded subjects (non-rush mode)
    use_effect(move || {
        let rush = *state.rush_mode.read();
        let batch_busy = *state.batch_loading_classes.read();
        if rush || batch_busy {
            return;
        }
        let unloaded: Vec<String> = state
            .registration
            .read()
            .as_ref()
            .map(|d| {
                d.subjects
                    .iter()
                    .filter(|s| !s.classes_loaded && !s.subject_code.is_empty())
                    .map(|s| s.subject_code.clone())
                    .collect()
            })
            .unwrap_or_default();
        if !unloaded.is_empty() {
            spawn(async move {
                state.load_classes_for_subjects(unloaded, Some(8)).await;
            });
        }
    });

    let semesters = state.semesters.read().clone();
    let selected_period_id = *state.selected_reg_period_id.read();
    let reg_data = state.registration.read().clone();
    let enrolled_courses = state.courses.read().clone();
    let loading = *state.loading.read();
    let student_class = state
        .user
        .read()
        .as_ref()
        .map(|u| u.class_name.trim().to_string())
        .unwrap_or_default();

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
    let active_phase = *phase_filter.read();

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
    let planned_split = registration_split_week(
        reg_data.as_ref(),
        &pinned_only,
        max_semester_week(&enrolled_courses),
    );
    let planned_entries_all: Vec<GridEntry> =
        sessions_for_registration_classes(&selected_classes, &hours, None)
            .into_iter()
            .map(|session| GridEntry { session, kind: GridKind::Registered })
            .chain(
                sessions_for_registration_classes(&pinned_only, &hours, None)
                    .into_iter()
                    .map(|session| GridEntry { session, kind: GridKind::Pinned }),
            )
            .collect();
    let planned_entries: Vec<GridEntry> = planned_entries_all
        .iter()
        .filter(|e| active_phase.matches(session_phase(&e.session, planned_split)))
        .cloned()
        .collect();
    let hidden_other_phase_count = planned_entries_all
        .len()
        .saturating_sub(planned_entries.len());
    let planned_conflicts = planned_entries
        .iter()
        .filter(|e| entry_has_conflict(e, &planned_entries))
        .count();
    let show_planned_now = *show_planned.read();
    let expand_all_now = *expand_all.read();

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
                            "Đã ghim {pinned_list.len()} lớp ({pinned_credits} TC) • gửi tuần tự chống nghẽn cổng trường"
                        }
                    }
                }
                if hunt_running {
                    span { class: "pill pill-green", "Đang săn" }
                } else if !pinned_list.is_empty() {
                    span { class: "pill pill-blue", "{pinned_list.len()} môn" }
                }
            }

            if *state.rush_mode.read() {
                div { class: "banner banner-info", style: "margin-top: 10px; font-size: 12px;",
                    "Chế độ săn môn: đã bỏ qua tải lịch/điểm khi mở app — chỉ gửi duy nhất API đăng ký."
                }
            } else if from_cache {
                div { class: "banner banner-info", style: "margin-top: 10px; font-size: 12.5px;",
                    "Đang dùng danh sách lớp lưu trên máy"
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
        // Bộ lọc Giai đoạn 1 / Giai đoạn 2 — đồng bộ TKB dự kiến & danh sách lớp
        // ====================================================================
        div { class: "segmented",
            button {
                class: if active_phase == PhaseFilter::All { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| {
                    phase_filter.set(PhaseFilter::All);
                    planned_selected.set(None);
                    toggled_subjects.write().clear();
                },
                "Tất cả"
            }
            button {
                class: if active_phase == PhaseFilter::Phase1 { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| {
                    phase_filter.set(PhaseFilter::Phase1);
                    planned_selected.set(None);
                    toggled_subjects.write().clear();
                },
                "Giai đoạn 1"
            }
            button {
                class: if active_phase == PhaseFilter::Phase2 { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| {
                    phase_filter.set(PhaseFilter::Phase2);
                    planned_selected.set(None);
                    toggled_subjects.write().clear();
                },
                "Giai đoạn 2"
            }
        }

        // ====================================================================
        // TKB tuần dự kiến: chỉ hiện các môn thuộc giai đoạn đang lọc
        // ====================================================================
        if !planned_entries_all.is_empty() {
            div { class: "row", style: "padding: 0 4px;",
                span { class: "section-label", style: "padding: 0;",
                    if active_phase == PhaseFilter::All {
                        "TKB tuần dự kiến"
                    } else {
                        "TKB tuần dự kiến • {active_phase.label()}"
                    }
                }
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
                if planned_entries.is_empty() {
                    div { class: "card", style: "padding: 14px 16px; text-align: center;",
                        div { class: "muted", style: "font-size: 13px;",
                            "Chưa có lớp đã đăng ký hoặc đã ghim nào thuộc {active_phase.label()}."
                        }
                    }
                } else {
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
                        if active_phase != PhaseFilter::Phase2 {
                            span { span { class: "sw ph-1" } "Giai đoạn 1 (tuần 1–{planned_split})" }
                        }
                        if active_phase != PhaseFilter::Phase1 {
                            span { span { class: "sw ph-2" } "Giai đoạn 2 (từ tuần {planned_split + 1})" }
                        }
                        if active_phase == PhaseFilter::All {
                            span { span { class: "sw ph-all" } "Cả kỳ" }
                        }
                        span { span { class: "sw pinned" } "Đã ghim" }
                        span { span { class: "sw conflict" } "Trùng lịch" }
                    }
                    if hidden_other_phase_count > 0 {
                        div { class: "muted", style: "font-size: 11.5px; padding: 0 2px;",
                            "Đang chỉ hiện {active_phase.label()} (đã ẩn {hidden_other_phase_count} buổi giai đoạn khác)."
                        }
                    }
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
                placeholder: "Tìm tên môn học, mã lớp hoặc giảng viên...",
                value: "{search}",
                oninput: move |e| {
                    search.set(e.value());
                    toggled_subjects.write().clear();
                },
            }
        }

        div { class: "chip-scroll",
            button {
                class: if active_filter == RegFilter::All { "chip active" } else { "chip" },
                onclick: move |_| {
                    filter.set(RegFilter::All);
                    toggled_subjects.write().clear();
                },
                "Tất cả"
            }
            if !student_class.is_empty() {
                button {
                    class: if active_filter == RegFilter::MyClass { "chip active" } else { "chip" },
                    onclick: move |_| {
                        filter.set(RegFilter::MyClass);
                        toggled_subjects.write().clear();
                    },
                    "★ Lớp {student_class}"
                }
            }
            button {
                class: if active_filter == RegFilter::NoConflict { "chip active" } else { "chip" },
                onclick: move |_| {
                    filter.set(RegFilter::NoConflict);
                    toggled_subjects.write().clear();
                },
                "Không trùng"
            }
            button {
                class: if active_filter == RegFilter::Available { "chip active" } else { "chip" },
                onclick: move |_| {
                    filter.set(RegFilter::Available);
                    toggled_subjects.write().clear();
                },
                "Còn chỗ"
            }
            button {
                class: if active_filter == RegFilter::Pinned { "chip active" } else { "chip" },
                onclick: move |_| {
                    filter.set(RegFilter::Pinned);
                    toggled_subjects.write().clear();
                },
                "Đã ghim ({pinned_list.len()})"
            }
            button {
                class: if active_filter == RegFilter::Selected { "chip active" } else { "chip" },
                onclick: move |_| {
                    filter.set(RegFilter::Selected);
                    toggled_subjects.write().clear();
                },
                "Đã ĐK ({selected_classes.len()})"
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
            Some(ref data) => {
                let loading_subj_now = state.loading_subject_code.read().clone();
                let mut visible_subjects = Vec::new();
                for subject in &data.subjects {
                    let mut evals: Vec<EvaluatedClass<'_>> = subject
                        .classes
                        .iter()
                        .filter_map(|cls| {
                            let expected_cls = cls
                                .raw_json
                                .get("expected_class")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            let matches_query = query.is_empty()
                                || subject.subject_name.to_lowercase().contains(&query)
                                || subject.subject_code.to_lowercase().contains(&query)
                                || cls.code.to_lowercase().contains(&query)
                                || cls.display_code.to_lowercase().contains(&query)
                                || expected_cls.to_lowercase().contains(&query)
                                || cls.timetables.iter().any(|t| {
                                    t.teacher_name.to_lowercase().contains(&query)
                                        || t.room_name.to_lowercase().contains(&query)
                                });
                            if !matches_query {
                                return None;
                            }
                            let phase = class_phase(cls, planned_split);
                            if !active_phase.matches(phase) {
                                return None;
                            }
                            let is_pinned = pinned_list.iter().any(|p| p.class.id == cls.id);
                            let is_my_class = is_default_class_for_student(cls, &student_class);
                            let mut conflicts = detect_conflicts_against_selected(cls, &conflict_baseline);
                            for c in detect_conflicts_against_enrolled(cls, &enrolled_courses) {
                                if !conflicts.iter().any(|x| {
                                    x.conflicting_subject == c.conflicting_subject
                                        && x.day_of_week == c.day_of_week
                                        && x.overlap_start_period == c.overlap_start_period
                                }) {
                                    conflicts.push(c);
                                }
                            }
                            let has_conflict = !conflicts.is_empty() || cls.is_overlap_server;
                            let matches_filter = match active_filter {
                                RegFilter::All => true,
                                RegFilter::MyClass => is_my_class,
                                RegFilter::NoConflict => !has_conflict || cls.is_selected,
                                RegFilter::Available => !cls.is_full && !cls.is_selected,
                                RegFilter::Pinned => is_pinned,
                                RegFilter::Selected => cls.is_selected,
                            };
                            if !matches_filter {
                                return None;
                            }
                            Some(EvaluatedClass {
                                cls,
                                conflicts,
                                has_conflict,
                                is_pinned,
                                is_my_class,
                                phase,
                            })
                        })
                        .collect();

                    let matches_subject_query = query.is_empty()
                        || subject.subject_name.to_lowercase().contains(&query)
                        || subject.subject_code.to_lowercase().contains(&query);
                    let keep_subject_row = matches_subject_query
                        && (active_filter == RegFilter::All
                            || (!subject.classes_loaded
                                && matches!(
                                    active_filter,
                                    RegFilter::MyClass
                                        | RegFilter::Available
                                        | RegFilter::NoConflict
                                )));

                    if !evals.is_empty() || keep_subject_row {
                        evals.sort_by(|a, b| {
                            let rank = |e: &EvaluatedClass<'_>| -> u8 {
                                if e.cls.is_selected {
                                    0
                                } else if e.is_pinned {
                                    1
                                } else if e.is_my_class && !e.cls.is_full && !e.has_conflict {
                                    2
                                } else if e.is_my_class && !e.cls.is_full {
                                    3
                                } else if !e.cls.is_full && !e.has_conflict {
                                    4
                                } else if !e.cls.is_full {
                                    5
                                } else if e.is_my_class {
                                    6
                                } else {
                                    7
                                }
                            };
                            rank(a).cmp(&rank(b)).then_with(|| a.cls.code.cmp(&b.cls.code))
                        });
                        visible_subjects.push((subject, evals));
                    }
                }

                let visible_count = visible_subjects.len();
                let default_open = expand_all_now
                    || !query.is_empty()
                    || active_filter == RegFilter::Pinned
                    || active_filter == RegFilter::Selected
                    || visible_count <= 3;

                let unloaded_visible_codes: Vec<String> = visible_subjects
                    .iter()
                    .filter(|(s, _)| !s.classes_loaded && !s.subject_code.is_empty())
                    .map(|(s, _)| s.subject_code.clone())
                    .collect();

                rsx! {
                    if visible_subjects.is_empty() {
                        div { class: "card empty-state", style: "padding: 28px 18px;",
                            div { style: "font-weight: 600; color: var(--text); font-size: 15px;",
                                "Không có lớp phù hợp với bộ lọc"
                            }
                            div { class: "muted", style: "font-size: 12.5px;",
                                "Thử đổi từ khóa tìm kiếm hoặc bỏ bớt bộ lọc để xem các lớp khác."
                            }
                            button {
                                class: "chip active",
                                style: "margin-top: 6px; padding: 7px 14px;",
                                onclick: move |_| {
                                    search.set(String::new());
                                    filter.set(RegFilter::All);
                                    phase_filter.set(PhaseFilter::All);
                                    toggled_subjects.write().clear();
                                },
                                "Hiện tất cả lớp"
                            }
                        }
                    } else {
                        if visible_count > 3 {
                            {
                                let codes_to_load = unloaded_visible_codes.clone();
                                rsx! {
                                    div { class: "row", style: "padding: 0 4px;",
                                        span { class: "muted", style: "font-size: 12px;",
                                            if *state.batch_loading_classes.read() {
                                                "Đang tự động tải lớp mở ({visible_count} môn)..."
                                            } else {
                                                "Chạm vào môn học để xem & chọn lớp mở ({visible_count} môn)"
                                            }
                                        }
                                        button {
                                            class: "chip",
                                            style: "padding: 4px 10px; font-size: 11.5px;",
                                            onclick: move |_| {
                                                let next = !*expand_all.read();
                                                expand_all.set(next);
                                                toggled_subjects.write().clear();
                                                if next && !codes_to_load.is_empty() {
                                                    let batch = codes_to_load.clone();
                                                    spawn(async move {
                                                        state.load_classes_for_subjects(batch, Some(8)).await;
                                                    });
                                                }
                                            },
                                            if default_open { "Thu gọn hết" } else { "Mở tất cả" }
                                        }
                                    }
                                }
                            }
                        }

                        for (subject, evals) in visible_subjects {
                            {
                                let subj_name = subject.subject_name.clone();
                                let subj_code = subject.subject_code.clone();
                                let classes_loaded = subject.classes_loaded;
                                let toggle_key = subj_name.clone();
                                let is_toggled = toggled_subjects.read().contains(&subj_name);
                                let is_open = if is_toggled { !default_open } else { default_open };
                                let is_loading_this = loading_subj_now.as_deref() == Some(subj_code.as_str());

                                let total_cls = evals.len();
                                let open_cls = evals.iter().filter(|e| !e.cls.is_full).count();
                                let valid_cls = evals.iter().filter(|e| !e.cls.is_full && !e.has_conflict).count();
                                let subj_selected = evals.iter().any(|e| e.cls.is_selected);
                                let subj_pinned = evals.iter().any(|e| e.is_pinned);
                                let subj_has_my_class = evals.iter().any(|e| e.is_my_class);

                                let card_cls = if subj_selected {
                                    "reg-subject-card has-selected"
                                } else if subj_pinned {
                                    "reg-subject-card has-pinned"
                                } else {
                                    "reg-subject-card"
                                };

                                rsx! {
                                    div { key: "{subj_name}", class: "{card_cls}",
                                        button {
                                            class: "reg-subject-head",
                                            onclick: move |_| {
                                                let will_open = !is_open;
                                                {
                                                    let mut list = toggled_subjects.write();
                                                    if let Some(pos) = list.iter().position(|x| x == &toggle_key) {
                                                        list.remove(pos);
                                                    } else {
                                                        list.push(toggle_key.clone());
                                                    }
                                                }
                                                if will_open && !classes_loaded && !subj_code.is_empty() {
                                                    let code = subj_code.clone();
                                                    spawn(async move {
                                                        state.load_classes_for_subject(code).await;
                                                    });
                                                }
                                            },
                                            div { style: "min-width: 0; flex: 1;",
                                                div { class: "reg-subject-title", "{subject.subject_name}" }
                                                div { class: "reg-subject-sub",
                                                    if !classes_loaded {
                                                        "{subject.credits} TC"
                                                        if !subject.subject_code.is_empty() {
                                                            " • {subject.subject_code}"
                                                        }
                                                        " • Chạm để tải danh sách lớp"
                                                    } else {
                                                        "{subject.credits} TC • {open_cls}/{total_cls} lớp còn chỗ"
                                                        if !subj_selected && valid_cls > 0 && valid_cls < open_cls {
                                                            " • {valid_cls} không trùng"
                                                        }
                                                    }
                                                }
                                            }
                                            div { class: "reg-subject-right",
                                                if subj_selected {
                                                    span { class: "pill pill-green", "Đã ĐK" }
                                                } else if subj_pinned {
                                                    span { class: "pill pill-blue", "Đã ghim" }
                                                } else if subj_has_my_class {
                                                    span { class: "reg-my-class-tag", "★ Lớp bạn" }
                                                } else if classes_loaded && open_cls == 0 {
                                                    span { class: "pill pill-red", "Hết chỗ" }
                                                }
                                                span {
                                                    class: if is_open { "reg-chevron open" } else { "reg-chevron" },
                                                    IconChevronRight { size: 17 }
                                                }
                                            }
                                        }

                                        if is_open {
                                            div { class: "reg-class-list",
                                                if is_loading_this {
                                                    div { class: "muted", style: "padding: 12px 4px; text-align: center; font-size: 12.5px;",
                                                        "Đang tải danh sách lớp học phần từ sv.tlu.edu.vn..."
                                                    }
                                                } else if evals.is_empty() {
                                                    div { class: "muted", style: "padding: 10px 4px; text-align: center; font-size: 12.5px;",
                                                        if classes_loaded && active_filter == RegFilter::MyClass {
                                                            "Môn này chưa có lớp mở riêng cho lớp {student_class}."
                                                        } else if classes_loaded {
                                                            "Hiện chưa có lớp học phần nào mở cho môn này."
                                                        } else {
                                                            "Chạm vào tên môn để tải danh sách lớp mở."
                                                        }
                                                    }
                                                }
                                                for ev in evals {
                                                    {
                                                        let cls = ev.cls;
                                                        let cls_id = cls.id;
                                                        let cls_clone = cls.clone();
                                                        let is_selected = cls.is_selected;
                                                        let is_full = cls.is_full;
                                                        let is_pinned = ev.is_pinned;
                                                        let is_my_class = ev.is_my_class;
                                                        let has_conflict = ev.has_conflict;
                                                        let label_code = if !cls.display_code.is_empty() {
                                                            &cls.display_code
                                                        } else {
                                                            &cls.code
                                                        };

                                                        let phase_accent = match ev.phase {
                                                            StudyPhase::Phase1 => "ph-1-accent",
                                                            StudyPhase::Phase2 => "ph-2-accent",
                                                            StudyPhase::FullSemester => "ph-all-accent",
                                                        };
                                                        let phase_tag_cls = match ev.phase {
                                                            StudyPhase::Phase1 => "reg-phase-tag ph-1",
                                                            StudyPhase::Phase2 => "reg-phase-tag ph-2",
                                                            StudyPhase::FullSemester => "reg-phase-tag ph-all",
                                                        };
                                                        let mut cls_card_classes = vec!["reg-class-card", phase_accent];
                                                        if is_selected {
                                                            cls_card_classes.push("is-selected");
                                                        } else if has_conflict {
                                                            cls_card_classes.push("is-conflict");
                                                        } else if is_my_class {
                                                            cls_card_classes.push("is-my-class");
                                                        } else if is_pinned {
                                                            cls_card_classes.push("is-pinned");
                                                        }
                                                        if is_full && !is_selected {
                                                            cls_card_classes.push("is-full");
                                                        }
                                                        let cls_card_class_str = cls_card_classes.join(" ");

                                                        rsx! {
                                                            div {
                                                                key: "{cls.id}",
                                                                class: "{cls_card_class_str}",

                                                                // Hàng 1: Mã lớp + nhãn giai đoạn + lớp mặc định | Tình trạng chỗ (1 badge gọn)
                                                                div { class: "reg-class-top",
                                                                    div { class: "reg-class-id-group",
                                                                        span { class: "reg-class-code", "{label_code}" }
                                                                        span { class: "{phase_tag_cls}", "{short_phase_label(ev.phase)}" }
                                                                        if is_my_class {
                                                                            span { class: "reg-my-class-tag",
                                                                                if student_class.is_empty() {
                                                                                    "★ Lớp của bạn"
                                                                                } else {
                                                                                    "★ Lớp của bạn ({student_class})"
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                    if is_selected {
                                                                        span { class: "pill pill-green", style: "font-size: 11px; padding: 3px 9px;", "Đã ĐK" }
                                                                    } else if is_full {
                                                                        span { class: "pill pill-red", style: "font-size: 11px; padding: 3px 9px;",
                                                                            "Đầy ({cls.number_student}/{cls.max_student})"
                                                                        }
                                                                    } else {
                                                                        span { class: "pill pill-blue", style: "font-size: 11px; padding: 3px 9px;",
                                                                            "Còn {cls.remaining_slots()} ({cls.number_student}/{cls.max_student})"
                                                                        }
                                                                    }
                                                                }

                                                                // Hàng 2: Lịch học tách cột rõ Thứ/Tiết | Giờ cụ thể • Phòng • Ngày học • Giảng viên
                                                                div { class: "reg-slot-list",
                                                                    if cls.timetables.is_empty() {
                                                                        div { class: "muted", style: "font-size: 12px;", "Chưa có lịch chi tiết" }
                                                                    } else {
                                                                        for slot in &cls.timetables {
                                                                            {
                                                                                let clock = format_slot_clock_range(slot, &hours);
                                                                                let date_range = format_slot_date_range(slot);
                                                                                rsx! {
                                                                                    div { class: "reg-slot-row",
                                                                                        span { class: "reg-time-chip",
                                                                                            "{short_day_label(slot.day_of_week)} • Tiết {slot.start_hour}–{slot.end_hour}"
                                                                                        }
                                                                                        div { class: "reg-slot-meta",
                                                                                            div {
                                                                                                if !clock.is_empty() {
                                                                                                    "{clock} • {slot.full_room()}"
                                                                                                } else {
                                                                                                    "{slot.full_room()}"
                                                                                                }
                                                                                            }
                                                                                            div { class: "reg-slot-teacher",
                                                                                                "{date_range}"
                                                                                            }
                                                                                            if !slot.teacher_name.is_empty() {
                                                                                                div { class: "reg-slot-teacher",
                                                                                                    "GV: {slot.teacher_name}"
                                                                                                }
                                                                                            }
                                                                                        }
                                                                                    }
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }

                                                                // Hàng 3: Cảnh báo trùng lịch (chỉ hiện khi thực sự trùng)
                                                                if has_conflict && !is_selected {
                                                                    div { class: "conflict-box", style: "margin-top: 0; padding: 8px 10px; font-size: 12px;",
                                                                        if ev.conflicts.is_empty() {
                                                                            div { class: "row-start",
                                                                                IconAlert { size: 13 }
                                                                                span { "Trùng lịch với môn đã chọn." }
                                                                            }
                                                                        } else {
                                                                            for cf in &ev.conflicts {
                                                                                div { class: "row-start",
                                                                                    IconAlert { size: 13 }
                                                                                    span { "{cf.describe()}" }
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }

                                                                // Hàng 4: Nút thao tác gọn gàng tách biệt ở chân thẻ
                                                                div { class: "reg-class-actions",
                                                                    if is_selected {
                                                                        button {
                                                                            class: "reg-btn-action cancel",
                                                                            disabled: loading,
                                                                            onclick: move |_| {
                                                                                spawn(async move {
                                                                                    state.toggle_register_class(cls_id, true).await;
                                                                                });
                                                                            },
                                                                            "Hủy đăng ký"
                                                                        }
                                                                    } else {
                                                                        button {
                                                                            class: if is_pinned { "reg-btn-pin active" } else { "reg-btn-pin" },
                                                                            onclick: move |_| state.toggle_pin_class(selected_period_id, cls_clone.clone()),
                                                                            IconBookmark { size: 13, filled: is_pinned }
                                                                            if is_pinned { "Đã ghim" } else { "Ghim săn" }
                                                                        }
                                                                        if !is_full {
                                                                            button {
                                                                                class: "reg-btn-action register",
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
