use std::collections::HashMap;

use dioxus::prelude::*;
use tlu_core::{
    analyze_gpa_improvement, calculate_gpa, simulate_gpa_with_overrides, EducationBlock,
    RetakePlan,
};

use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradesSubTab {
    Marks,
    Program,
    GoalPlanner,
}

fn grade_pill_class(letter: &str) -> &'static str {
    match letter.trim().to_uppercase().as_str() {
        "A" => "pill pill-green",
        "B" => "pill pill-blue",
        "C" => "pill pill-amber",
        "D" => "pill pill-gray",
        "F" => "pill pill-red",
        _ => "pill pill-gray",
    }
}

#[component]
pub fn GradesView() -> Element {
    let mut sub_tab = use_signal(|| GradesSubTab::Marks);
    let active = *sub_tab.read();

    rsx! {
        div { class: "segmented",
            button {
                class: if active == GradesSubTab::Marks { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| sub_tab.set(GradesSubTab::Marks),
                "Bảng điểm"
            }
            button {
                class: if active == GradesSubTab::Program { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| sub_tab.set(GradesSubTab::Program),
                "Tiến độ CTĐT"
            }
            button {
                class: if active == GradesSubTab::GoalPlanner { "seg-btn active" } else { "seg-btn" },
                onclick: move |_| sub_tab.set(GradesSubTab::GoalPlanner),
                "Cải thiện GPA"
            }
        }

        match active {
            GradesSubTab::Marks => rsx! { MarksSection {} },
            GradesSubTab::Program => rsx! { EducationProgramSection {} },
            GradesSubTab::GoalPlanner => rsx! { GpaImprovementSection {} },
        }
    }
}

#[component]
pub fn MarksSection() -> Element {
    let state = use_context::<AppState>();
    let mut selected_sem_id = use_signal(|| 0i64); // 0 = all semesters
    let mut search = use_signal(String::new);

    let marks = state.grades.read().clone();
    let gpa = calculate_gpa(&marks);
    let active_sem = *selected_sem_id.read();
    let query = search.read().trim().to_lowercase();

    let filtered_marks: Vec<_> = marks
        .iter()
        .filter(|m| {
            let sem_ok = active_sem == 0 || m.semester_id == active_sem;
            let q_ok = query.is_empty()
                || m.subject_name.to_lowercase().contains(&query)
                || m.subject_code.to_lowercase().contains(&query);
            sem_ok && q_ok
        })
        .collect();

    // TLU 5-tier scale: A=4, B=3, C=2, D=1, F=0
    let labels = ["A", "B", "C", "D", "F"];

    rsx! {
        div { class: "hero-card",
            div { class: "row",
                div {
                    div { class: "hero-label", "GPA Tích lũy (Thang A-B-C-D-F: 4-3-2-1-0)" }
                    div { class: "hero-value", "{gpa.gpa_4:.2}" }
                }
                span {
                    style: "background: rgba(255,255,255,0.2); padding: 6px 12px; border-radius: 999px; font-weight: 700; font-size: 13px;",
                    "Xếp loại: {gpa.standing}"
                }
            }

            div { class: "hero-grid",
                div { class: "hero-metric",
                    div { class: "hero-metric-label", "GPA Hệ 10" }
                    div { class: "hero-metric-value", "{gpa.gpa_10:.2}" }
                }
                div { class: "hero-metric",
                    div { class: "hero-metric-label", "Tín chỉ đạt / tính GPA" }
                    div { class: "hero-metric-value",
                        "{gpa.total_passed_credits} / {gpa.total_counted_credits} TC"
                    }
                }
            }
        }

        div { class: "card",
            div { style: "font-weight: 700; font-size: 13px; margin-bottom: 8px;",
                "Phân bố điểm chữ (A=4 • B=3 • C=2 • D=1 • F=0)"
            }
            div { class: "row-wrap",
                for (idx, lbl) in labels.iter().enumerate() {
                    if gpa.grade_counts[idx] > 0 {
                        span { key: "{lbl}", class: "{grade_pill_class(lbl)}",
                            "{lbl}: {gpa.grade_counts[idx]}"
                        }
                    }
                }
            }
        }

        if !gpa.by_semester.is_empty() {
            div { class: "chip-scroll",
                button {
                    class: if active_sem == 0 { "chip active" } else { "chip" },
                    onclick: move |_| selected_sem_id.set(0),
                    "Tất cả ({marks.len()})"
                }
                for sem in &gpa.by_semester {
                    {
                        let sid = sem.semester_id;
                        rsx! {
                            button {
                                key: "{sid}",
                                class: if active_sem == sid { "chip active" } else { "chip" },
                                onclick: move |_| selected_sem_id.set(sid),
                                "{sem.semester_name} • {sem.gpa_4:.2}"
                            }
                        }
                    }
                }
            }
        }

        input {
            class: "input",
            r#type: "search",
            placeholder: "Tìm môn học theo tên hoặc mã...",
            value: "{search}",
            oninput: move |e| search.set(e.value()),
        }

        if filtered_marks.is_empty() {
            div { class: "card empty-state",
                div { style: "font-size: 32px; margin-bottom: 8px;", "🎓" }
                div { style: "font-weight: 700; color: var(--text);", "Chưa có dữ liệu điểm" }
            }
        } else {
            for m in filtered_marks {
                div {
                    key: "{m.semester_id}-{m.subject_code}-{m.study_time}",
                    class: "card",
                    div { class: "row",
                        div { style: "flex: 1;",
                            div { style: "font-weight: 700; font-size: 15px;", "{m.subject_name}" }
                            div { class: "muted", style: "margin-top: 2px;",
                                "{m.subject_code} • {m.credits} TC"
                                if !m.semester_name.is_empty() {
                                    " • {m.semester_name}"
                                }
                            }
                        }
                        span {
                            class: "{grade_pill_class(&m.char_mark)}",
                            style: "font-size: 14px; padding: 5px 11px;",
                            if m.char_mark.is_empty() { "—" } else { "{m.char_mark}" }
                        }
                    }

                    div { class: "row-wrap", style: "margin-top: 8px;",
                        if let Some(qt) = m.mark_qt {
                            span { class: "pill pill-gray", "QT: {qt:.1}" }
                        }
                        if let Some(thi) = m.mark_thi {
                            span { class: "pill pill-gray", "Thi: {thi:.1}" }
                        }
                        if let Some(tk) = m.mark {
                            span { class: "pill pill-blue", "Tổng kết: {tk:.1}" }
                        }
                        if !m.is_calculate_mark {
                            span { class: "pill pill-gray", "Không tính GPA" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn EducationProgramSection() -> Element {
    let state = use_context::<AppState>();
    let mut only_incomplete = use_signal(|| false);
    let program = state.education_program.read().clone();

    match program {
        None => rsx! {
            div { class: "card empty-state",
                div { style: "font-size: 32px; margin-bottom: 8px;", "📚" }
                div { style: "font-weight: 700; color: var(--text);",
                    "Chưa có dữ liệu chương trình đào tạo"
                }
                div { class: "muted", style: "margin-top: 4px;",
                    "Nhấn nút Tải lại ở góc phải để đồng bộ CTĐT từ sinhvien1.tlu.edu.vn."
                }
            }
        },
        Some(prog) => {
            let show_only_todo = *only_incomplete.read();
            let pct = prog.completion_percent;
            let info = &prog.program_info;

            rsx! {
                div { class: "hero-card",
                    div { class: "row",
                        div {
                            div { class: "hero-label", "Hoàn thành chương trình đào tạo" }
                            div { class: "hero-value", "{pct:.1}%" }
                        }
                        if !info.class_code.is_empty() {
                            span {
                                style: "background: rgba(255,255,255,0.2); padding: 6px 12px; border-radius: 999px; font-weight: 700; font-size: 12px;",
                                "{info.class_code}"
                            }
                        }
                    }

                    if !info.program_name.is_empty() {
                        div { style: "font-size: 13px; opacity: 0.92; margin-bottom: 10px;",
                            "{info.program_name}"
                        }
                    }

                    div { class: "hero-grid",
                        div { class: "hero-metric",
                            div { class: "hero-metric-label", "Tín chỉ đã tích lũy" }
                            div { class: "hero-metric-value",
                                "{prog.total_passed_credits} / {prog.total_required_credits} TC"
                            }
                        }
                        div { class: "hero-metric",
                            div { class: "hero-metric-label", "Còn lại (Tính GPA)" }
                            div { class: "hero-metric-value",
                                "{prog.remaining_credits} TC ({prog.remaining_gpa_credits} GPA)"
                            }
                        }
                    }

                    div { class: "progress-track",
                        div { class: "progress-fill", style: "width: {pct:.1}%;" }
                    }
                    div { style: "font-size: 12px; opacity: 0.9; margin-top: 6px; display: flex; justify-content: space-between;",
                        span { "Đã hoàn thành: {prog.completed_subjects_count} môn" }
                        span { "Chưa hoàn thành: {prog.incomplete_subjects_count} môn" }
                    }
                }

                div { class: "chip-scroll",
                    button {
                        class: if !show_only_todo { "chip active" } else { "chip" },
                        onclick: move |_| only_incomplete.set(false),
                        "Tất cả môn CTĐT"
                    }
                    button {
                        class: if show_only_todo { "chip active" } else { "chip" },
                        onclick: move |_| only_incomplete.set(true),
                        "Chỉ xem môn chưa học ({prog.incomplete_subjects_count})"
                    }
                }

                for block in &prog.blocks {
                    EducationBlockCard {
                        key: "{block.id}-{block.display_name}",
                        block: block.clone(),
                        only_incomplete: show_only_todo,
                    }
                }
            }
        }
    }
}

#[component]
fn EducationBlockCard(block: EducationBlock, only_incomplete: bool) -> Element {
    let mut expanded = use_signal(|| true);
    let is_open = *expanded.read();

    let pct = if block.total_credits > 0 {
        ((block.passed_credits as f64 / block.total_credits as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    let visible_subjects: Vec<_> = block
        .subjects
        .iter()
        .filter(|s| !only_incomplete || !s.passed)
        .collect();

    rsx! {
        div { class: "card",
            div {
                class: "row",
                style: "cursor: pointer;",
                onclick: move |_| expanded.set(!is_open),
                div { style: "flex: 1;",
                    div { style: "font-weight: 700; font-size: 15px;", "{block.display_name}" }
                    div { class: "row-wrap", style: "margin-top: 4px;",
                        span {
                            class: if block.is_complete { "pill pill-green" } else { "pill pill-blue" },
                            "{block.passed_credits}/{block.total_credits} TC ({pct:.0}%)"
                        }
                        if block.is_complete {
                            span { class: "pill pill-green", "✓ Hoàn thành" }
                        }
                        if block.is_excluded_from_gpa {
                            span { class: "pill pill-gray", "Điều kiện / Không tính GPA" }
                        }
                    }
                }
                span { class: "muted", style: "font-weight: 700;",
                    if is_open { "▾" } else { "▸" }
                }
            }

            div { class: "progress-track-light",
                div {
                    class: if block.is_complete { "progress-fill-green" } else { "progress-fill-accent" },
                    style: "width: {pct:.1}%;",
                }
            }

            if is_open {
                for subj in visible_subjects {
                    div {
                        key: "{subj.id}-{subj.subject_code}",
                        style: "border-top: 1px solid var(--border); margin-top: 9px; padding-top: 9px;",
                        div { class: "row",
                            div { style: "flex: 1;",
                                div { style: "font-weight: 600; font-size: 14px;",
                                    if subj.passed { "✓ " } else { "○ " }
                                    "{subj.subject_name}"
                                }
                                div { class: "muted", style: "font-size: 12px;",
                                    "{subj.subject_code} • {subj.credits} TC"
                                }
                            }
                            if subj.passed {
                                span {
                                    class: "{grade_pill_class(&subj.char_mark)}",
                                    if subj.char_mark.is_empty() { "Đạt" } else { "{subj.char_mark}" }
                                }
                            } else {
                                span { class: "pill pill-amber", "Chưa đạt" }
                            }
                        }
                    }
                }

                for child in &block.children {
                    div { style: "margin-top: 10px;",
                        EducationBlockCard {
                            key: "child-{child.id}-{child.display_name}",
                            block: child.clone(),
                            only_incomplete: only_incomplete,
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn GpaImprovementSection() -> Element {
    let state = use_context::<AppState>();
    let mut target_gpa_str = use_signal(|| "3.20".to_string());
    let mut include_remaining = use_signal(|| false);
    let mut future_grade = use_signal(|| 3.0_f64);
    let mut overrides = use_signal(HashMap::<String, f64>::new);

    let marks = state.grades.read().clone();
    let program = state.education_program.read().clone();
    let prog_remaining_gpa = program
        .as_ref()
        .map(|p| p.remaining_gpa_credits)
        .unwrap_or(0);

    let target_gpa = target_gpa_str
        .read()
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .unwrap_or(3.20)
        .clamp(0.0, 4.0);

    let effective_remaining = if *include_remaining.read() {
        prog_remaining_gpa
    } else {
        0
    };
    let future_g4 = *future_grade.read();

    let analysis = analyze_gpa_improvement(&marks, target_gpa, effective_remaining, future_g4);
    let current_overrides = overrides.read().clone();
    let sim = simulate_gpa_with_overrides(
        &marks,
        target_gpa,
        effective_remaining,
        future_g4,
        &current_overrides,
    );

    let apply_plan = |plan: &RetakePlan| -> HashMap<String, f64> {
        let mut map = HashMap::new();
        for item in &plan.items {
            map.insert(item.subject_code.trim().to_uppercase(), item.to_gpa4);
        }
        map
    };

    let plan_b = analysis.plan_to_b.clone();
    let plan_a = analysis.plan_to_a.clone();

    rsx! {
        div { class: "hero-card",
            div { class: "row",
                div {
                    div { class: "hero-label", "GPA dự kiến sau cải thiện" }
                    div { class: "hero-value",
                        "{sim.simulated_gpa:.2} / {target_gpa:.2}"
                    }
                }
                span {
                    style: if sim.reaches_target {
                        "background: rgba(74,222,128,0.28); color: #fff; padding: 6px 12px; border-radius: 999px; font-weight: 700; font-size: 12px;"
                    } else {
                        "background: rgba(251,191,36,0.28); color: #fff; padding: 6px 12px; border-radius: 999px; font-weight: 700; font-size: 12px;"
                    },
                    if sim.reaches_target {
                        "✓ Đạt mục tiêu ({sim.standing})"
                    } else {
                        "Còn thiếu {sim.shortfall_gpa:.2}"
                    }
                }
            }

            div { class: "hero-grid",
                div { class: "hero-metric",
                    div { class: "hero-metric-label", "GPA hiện tại / Tối đa" }
                    div { class: "hero-metric-value",
                        "{analysis.current_gpa:.2} → {analysis.max_possible_gpa:.2}"
                    }
                }
                div { class: "hero-metric",
                    div { class: "hero-metric-label", "Đang chọn học cải thiện" }
                    div { class: "hero-metric-value",
                        "{sim.retake_subjects_count} môn • {sim.retake_credits} TC (+{sim.delta_from_baseline:.2})"
                    }
                }
            }
        }

        div { class: "card", style: "display: flex; flex-direction: column; gap: 10px;",
            div { class: "row",
                div {
                    div { style: "font-weight: 700; font-size: 15px;", "Mục tiêu GPA (Hệ 4.0)" }
                    div { class: "muted", style: "font-size: 11px;",
                        "Thang điểm TLU: A=4 • B=3 • C=2 • D=1 • F=0"
                    }
                }
                input {
                    class: "input",
                    style: "width: 96px; padding: 7px 10px; text-align: center; font-weight: 700;",
                    r#type: "text",
                    value: "{target_gpa_str}",
                    oninput: move |e| target_gpa_str.set(e.value()),
                }
            }

            div { class: "chip-scroll",
                button {
                    class: if (target_gpa - 2.50).abs() < 0.01 { "chip active" } else { "chip" },
                    onclick: move |_| target_gpa_str.set("2.50".to_string()),
                    "Khá (2.50)"
                }
                button {
                    class: if (target_gpa - 3.20).abs() < 0.01 { "chip active" } else { "chip" },
                    onclick: move |_| target_gpa_str.set("3.20".to_string()),
                    "Giỏi (3.20)"
                }
                button {
                    class: if (target_gpa - 3.60).abs() < 0.01 { "chip active" } else { "chip" },
                    onclick: move |_| target_gpa_str.set("3.60".to_string()),
                    "Xuất sắc (3.60)"
                }
            }

            if prog_remaining_gpa > 0 {
                div { style: "border-top: 1px solid var(--border); padding-top: 10px;",
                    div { class: "segmented",
                        button {
                            class: if !*include_remaining.read() { "seg-btn active" } else { "seg-btn" },
                            onclick: move |_| include_remaining.set(false),
                            "Chỉ môn đã học"
                        }
                        button {
                            class: if *include_remaining.read() { "seg-btn active" } else { "seg-btn" },
                            onclick: move |_| include_remaining.set(true),
                            "Gồm {prog_remaining_gpa} TC còn lại"
                        }
                    }

                    if *include_remaining.read() {
                        div { class: "row", style: "margin-top: 8px;",
                            span { class: "muted", "Dự kiến điểm các môn chưa học:" }
                            div { class: "row-wrap",
                                for (lbl, val) in [("C (2)", 2.0_f64), ("B (3)", 3.0_f64), ("A (4)", 4.0_f64)] {
                                    button {
                                        key: "fut-{lbl}",
                                        class: if (future_g4 - val).abs() < 0.05 { "chip active" } else { "chip" },
                                        onclick: move |_| future_grade.set(val),
                                        "{lbl}"
                                    }
                                }
                            }
                        }
                        if let Some(req_avg) = analysis.required_avg_on_remaining {
                            div { class: "muted", style: "margin-top: 6px; font-size: 12px;",
                                if req_avg <= 4.0 {
                                    "Nếu không học cải thiện, {prog_remaining_gpa} TC còn lại cần đạt TB ≥ {req_avg:.2}/4.0."
                                } else {
                                    "⚠ Kể cả đạt toàn A (4.0) các môn chưa học vẫn chưa đủ — cần học cải thiện thêm!"
                                }
                            }
                        }
                    }
                }
            }
        }

        // Auto-suggested Retake Plans (strictly B = 3.0 and A = 4.0)
        div { class: "card", style: "display: flex; flex-direction: column; gap: 10px;",
            div { class: "row",
                div { style: "font-weight: 700; font-size: 15px;", "Gợi ý gói cải thiện tối ưu" }
                if !current_overrides.is_empty() {
                    button {
                        class: "icon-btn",
                        style: "font-size: 12px; padding: 4px 10px;",
                        onclick: move |_| overrides.set(HashMap::new()),
                        "Đặt lại"
                    }
                }
            }

            if analysis.already_meets_target {
                div { class: "banner banner-success",
                    "✓ GPA dự kiến hiện tại ({analysis.baseline_projected_gpa:.2}) đã đạt mục tiêu {target_gpa:.2}, chưa cần học cải thiện thêm!"
                }
            } else {
                for (plan, title) in [
                    (plan_a, "Cải thiện lên A (4.0)"),
                    (plan_b, "Cải thiện lên B (3.0)"),
                ] {
                    {
                        let plan_clone = plan.clone();
                        let status_pill = if plan.reaches_target {
                            ("pill pill-green", format!("Đạt • GPA {:.2}", plan.resulting_gpa))
                        } else {
                            ("pill pill-amber", format!("Tối đa {:.2}", plan.resulting_gpa))
                        };
                        rsx! {
                            div {
                                key: "{title}",
                                style: "border: 1px solid var(--border); border-radius: 12px; padding: 10px 12px; background: var(--surface-secondary);",
                                div { class: "row",
                                    div {
                                        div { style: "font-weight: 700; font-size: 14px;", "{title}" }
                                        div { class: "muted", style: "font-size: 12px;",
                                            "{plan.items.len()} môn • {plan.total_retake_credits} TC cần học cải thiện"
                                        }
                                    }
                                    span { class: "{status_pill.0}", "{status_pill.1}" }
                                }
                                if !plan.items.is_empty() {
                                    div { class: "muted", style: "font-size: 12px; margin-top: 6px;",
                                        {
                                            let summary: String = plan
                                                .items
                                                .iter()
                                                .map(|i| format!("{} ({}→{})", i.subject_name, i.from_letter, i.to_letter))
                                                .collect::<Vec<_>>()
                                                .join(", ");
                                            rsx! { "Đề xuất: {summary}" }
                                        }
                                    }
                                    button {
                                        class: "btn-secondary",
                                        style: "margin-top: 8px; padding: 8px 12px; font-size: 13px;",
                                        onclick: move |_| {
                                            overrides.set(apply_plan(&plan_clone));
                                        },
                                        "Áp dụng mô phỏng gói lên {plan.target_grade_label}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        div { class: "muted", style: "font-weight: 700; margin-top: 2px;",
            "Các môn có thể học cải thiện ({analysis.candidates.len()} môn • xếp theo hiệu quả tăng GPA)"
        }

        if analysis.candidates.is_empty() {
            div { class: "card empty-state",
                div { style: "font-size: 28px; margin-bottom: 6px;", "🏆" }
                div { style: "font-weight: 700; color: var(--text);",
                    "Tất cả các môn tính GPA của bạn đều đã đạt A (4.0)!"
                }
            }
        } else {
            for cand in &analysis.candidates {
                {
                    let code_key = cand.subject_code.trim().to_uppercase();
                    let picked = current_overrides.get(&code_key).copied();
                    let k_keep = code_key.clone();
                    let k_b = code_key.clone();
                    let k_a = code_key.clone();

                    rsx! {
                        div { key: "cand-{code_key}", class: "card",
                            div { class: "row",
                                div { style: "flex: 1;",
                                    div { style: "font-weight: 700; font-size: 15px;",
                                        "{cand.subject_name}"
                                    }
                                    div { class: "muted", style: "font-size: 12px;",
                                        "{cand.subject_code} • {cand.credits} TC"
                                        if let Some(m10) = cand.current_mark10 {
                                            " • Điểm hệ 10: {m10:.1}"
                                        }
                                    }
                                }
                                span {
                                    class: "{grade_pill_class(&cand.current_letter)}",
                                    style: "font-size: 13px; padding: 4px 10px;",
                                    "{cand.current_letter} ({cand.current_gpa4:.0})"
                                }
                            }

                            div { class: "grade-choice-row",
                                button {
                                    class: if picked.is_none() { "grade-choice-btn active" } else { "grade-choice-btn" },
                                    onclick: move |_| {
                                        let mut map = overrides.write();
                                        map.remove(&k_keep);
                                    },
                                    span { "Giữ {cand.current_letter}" }
                                    span { style: "font-size: 10px; opacity: 0.8;", "+0.00" }
                                }
                                button {
                                    class: if picked == Some(3.0) { "grade-choice-btn active" } else { "grade-choice-btn" },
                                    disabled: cand.gain_to_b.is_none(),
                                    onclick: move |_| {
                                        let mut map = overrides.write();
                                        map.insert(k_b.clone(), 3.0);
                                    },
                                    span { "Lên B (3)" }
                                    span { style: "font-size: 10px; opacity: 0.85;",
                                        if let Some(g) = cand.gain_to_b { "+{g:.2}" } else { "—" }
                                    }
                                }
                                button {
                                    class: if picked == Some(4.0) { "grade-choice-btn active" } else { "grade-choice-btn" },
                                    disabled: cand.gain_to_a.is_none(),
                                    onclick: move |_| {
                                        let mut map = overrides.write();
                                        map.insert(k_a.clone(), 4.0);
                                    },
                                    span { "Lên A (4)" }
                                    span { style: "font-size: 10px; opacity: 0.85;",
                                        if let Some(g) = cand.gain_to_a { "+{g:.2}" } else { "—" }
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
