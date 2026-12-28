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
    Queued,
    Available,
}

#[component]
pub fn RegistrationView() -> Element {
    let mut state = use_context::<AppState>();
    let mut search = use_signal(String::new);
    let mut filter = use_signal(|| RegFilter::All);
    let mut show_rush_panel = use_signal(|| true);

    let semesters = state.semesters.read().clone();
    let selected_period_id = *state.selected_reg_period_id.read();
    let reg_data = state.registration.read().clone();
    let enrolled_courses = state.courses.read().clone();
    let loading = *state.loading.read();

    let queue_ids = state.reg_queue.read().clone();
    let worker_running = *state.reg_worker_running.read();
    let retry_interval = *state.reg_retry_interval_ms.read();
    let watch_full = *state.reg_watch_full_slots.read();
    let logs = state.reg_logs.read().clone();
    let keep_alive = *state.keep_alive_active.read();
    let last_ping = *state.last_ping_ms.read();
    let mirrors = state.mirror_health.read().clone();
    let cache_label = state.reg_cache_label.read().clone();
    let from_cache = *state.reg_from_offline_cache.read();
    let active_host = state
        .client
        .read()
        .base_url()
        .replace("https://", "")
        .replace("http://", "");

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

    // Classes already selected on server OR queued for registration (for conflict detection)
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

    let queued_classes: Vec<RegistrationClass> = reg_data
        .as_ref()
        .map(|d| {
            d.subjects
                .iter()
                .flat_map(|s| s.classes.iter())
                .filter(|c| queue_ids.contains(&c.id))
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let mut conflict_baseline: Vec<&RegistrationClass> = selected_classes.iter().collect();
    for qc in &queued_classes {
        if !conflict_baseline.iter().any(|x| x.id == qc.id) {
            conflict_baseline.push(qc);
        }
    }

    let total_selected_credits: u32 = selected_classes.iter().map(|c| c.credits as u32).sum();
    let panel_open = *show_rush_panel.read();

    rsx! {
        // ====================================================================
        // Chế độ Chống nghẽn (Giờ G) — Gemini Hero Panel
        // ====================================================================
        div { class: "gm-hero", style: "padding: 16px;",
            div {
                class: "row",
                style: "cursor: pointer;",
                onclick: move |_| show_rush_panel.set(!panel_open),
                div {
                    div { class: "gm-hero-eyebrow",
                        GeminiSparkle { size: 15 }
                        "Chế độ Chống nghẽn (Giờ cao điểm)"
                    }
                    div { class: "muted", style: "font-size: 12px; margin-top: 3px;",
                        "Server: {active_host}"
                        if let Some(ms) = last_ping {
                            " • {ms}ms"
                        }
                        if let Some(ref lbl) = cache_label {
                            " • Cache: {lbl}"
                        }
                    }
                }
                span { class: if worker_running { "pill pill-green" } else { "pill pill-blue" },
                    if worker_running { "Đang chạy" } else if panel_open { "Thu gọn" } else { "Mở rộng" }
                }
            }

            if from_cache {
                div { class: "banner banner-info", style: "margin-top: 10px; font-size: 12.5px;",
                    "Máy chủ đang nghẽn — đang dùng danh sách lớp đã lưu offline để bạn vẫn gửi đăng ký trực tiếp."
                }
            }

            if panel_open {
                // Quick server resilience tools: Ping mirrors + Keep-alive Pre-warm
                div { class: "row-wrap", style: "margin-top: 12px;",
                    button {
                        class: "chip",
                        onclick: move |_| {
                            spawn(async move {
                                state.check_mirrors_and_pick_fastest().await;
                            });
                        },
                        "Chọn server nhanh nhất"
                    }
                    button {
                        class: if keep_alive { "chip active" } else { "chip" },
                        onclick: move |_| {
                            spawn(async move {
                                state.run_keep_alive_loop().await;
                            });
                        },
                        if keep_alive { "✓ Đang giữ ấm kết nối" } else { "Giữ kết nối (Pre-warm)" }
                    }
                    button {
                        class: if watch_full { "chip active" } else { "chip" },
                        onclick: move |_| state.reg_watch_full_slots.set(!watch_full),
                        if watch_full { "✓ Tự canh lớp đầy mở slot" } else { "Canh lớp đầy mở slot" }
                    }
                }

                // Mirror health results (if checked)
                if !mirrors.is_empty() {
                    div { class: "row-wrap", style: "margin-top: 8px;",
                        for m in &mirrors {
                            {
                                let short_host = m.host.replace("https://", "");
                                let pill_cls = if m.reachable { "pill pill-green" } else { "pill pill-red" };
                                rsx! {
                                    span { key: "{short_host}", class: "{pill_cls}", style: "font-size: 11px;",
                                        "{short_host}: {m.detail}"
                                    }
                                }
                            }
                        }
                    }
                }

                // Queue status + retry interval + Start/Stop button
                div { class: "divider-item", style: "margin-top: 12px;",
                    div { class: "row",
                        div {
                            div { style: "font-weight: 600; font-size: 13.5px;",
                                "Hàng đợi tự gửi lại ({queued_classes.len()} lớp)"
                            }
                            div { class: "muted", style: "font-size: 12px;",
                                "Tự chuyển mirror & thử lại khi gặp 502/503/504/timeout"
                            }
                        }
                        div { class: "row-wrap",
                            for (lbl, ms) in [("1.5s", 1500u64), ("2s", 2000u64), ("4s", 4000u64)] {
                                button {
                                    key: "iv-{ms}",
                                    class: if retry_interval == ms { "chip active" } else { "chip" },
                                    style: "padding: 4px 9px; font-size: 11.5px;",
                                    onclick: move |_| state.reg_retry_interval_ms.set(ms),
                                    "{lbl}"
                                }
                            }
                        }
                    }

                    if !queued_classes.is_empty() {
                        div { class: "row-wrap", style: "margin-top: 8px;",
                            for qc in &queued_classes {
                                {
                                    let qid = qc.id;
                                    let qcode = if !qc.display_code.is_empty() {
                                        &qc.display_code
                                    } else {
                                        &qc.code
                                    };
                                    rsx! {
                                        button {
                                            key: "qchip-{qid}",
                                            class: "pill pill-blue",
                                            style: "border: none; cursor: pointer;",
                                            onclick: move |_| state.toggle_queue_class(qid),
                                            "{qc.subject_name} ({qcode}) ✕"
                                        }
                                    }
                                }
                            }
                        }
                    }

                    button {
                        class: if worker_running { "btn-secondary" } else { "btn-primary" },
                        style: if worker_running {
                            "margin-top: 10px; padding: 11px 16px; color: var(--red); border-color: var(--red-soft); background: var(--red-soft);"
                        } else {
                            "margin-top: 10px; padding: 11px 16px;"
                        },
                        onclick: move |_| {
                            spawn(async move {
                                state.start_or_stop_queue_worker().await;
                            });
                        },
                        if worker_running {
                            "Dừng gửi hàng đợi"
                        } else {
                            "Bắt đầu gửi hàng đợi ({queued_classes.len()} lớp)"
                        }
                    }
                }

                // Live activity log
                if !logs.is_empty() {
                    div {
                        style: "margin-top: 10px; background: var(--bg); border: 1px solid var(--border); border-radius: 14px; padding: 10px 12px; max-height: 120px; overflow-y: auto; font-size: 11.5px; color: var(--text-2); display: flex; flex-direction: column; gap: 4px;",
                        for (idx, line) in logs.iter().enumerate() {
                            div { key: "log-{idx}", "{line}" }
                        }
                    }
                }
            }
        }

        // Summary bar
        div { class: "row", style: "padding: 0 4px;",
            span { class: "section-label", style: "padding: 0;", "Đăng ký học phần" }
            span { class: "pill pill-blue",
                "{selected_classes.len()} môn đã ĐK • {total_selected_credits} TC"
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
                class: if active_filter == RegFilter::Queued { "chip active" } else { "chip" },
                onclick: move |_| filter.set(RegFilter::Queued),
                "Hàng đợi ({queued_classes.len()})"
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
                        "Chưa có đợt đăng ký đang mở"
                    }
                    div { class: "muted",
                        "Hãy tải danh sách môn trước giờ mở cổng để app tự lưu cache offline phòng khi trường nghẽn."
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
                                let in_queue = queue_ids.contains(&cls.id);
                                let matches_filter = match active_filter {
                                    RegFilter::All => true,
                                    RegFilter::Selected => cls.is_selected,
                                    RegFilter::Queued => in_queue,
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
                                            let is_selected = cls.is_selected;
                                            let is_full = cls.is_full;
                                            let in_queue = queue_ids.contains(&cls_id);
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
                                                                    class: if in_queue { "chip active" } else { "chip" },
                                                                    style: "padding: 7px 11px; font-size: 12px;",
                                                                    onclick: move |_| state.toggle_queue_class(cls_id),
                                                                    if in_queue { "✓ Hàng đợi" } else if is_full { "+ Canh slot" } else { "+ Hàng đợi" }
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
