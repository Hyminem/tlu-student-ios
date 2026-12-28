use dioxus::prelude::*;
use tlu_core::format_vnd;

use crate::state::AppState;

#[component]
pub fn TuitionView() -> Element {
    let state = use_context::<AppState>();
    let tuition = state.tuition.read().clone();

    match tuition {
        None => rsx! {
            div { class: "card empty-state",
                div { style: "font-size: 32px; margin-bottom: 8px;", "💳" }
                div { style: "font-weight: 700; color: var(--text);", "Chưa có dữ liệu học phí" }
                div { class: "muted", style: "margin-top: 4px;",
                    "Nhấn nút Làm mới ở góc phải để tải công nợ từ sinhvien1.tlu.edu.vn."
                }
            }
        },
        Some(summary) => {
            let pct = if summary.total_payable > 0.0 {
                ((summary.total_paid / summary.total_payable) * 100.0).clamp(0.0, 100.0)
            } else {
                100.0
            };

            rsx! {
                // Hero summary card
                div { class: "hero-card",
                    div { class: "hero-label", "Số tiền còn phải nộp" }
                    div { class: "hero-value", "{format_vnd(summary.remaining_amount)}" }

                    div { class: "hero-grid",
                        div { class: "hero-metric",
                            div { class: "hero-metric-label", "Tổng phải nộp" }
                            div { class: "hero-metric-value", "{format_vnd(summary.total_payable)}" }
                        }
                        div { class: "hero-metric",
                            div { class: "hero-metric-label", "Đã thanh toán" }
                            div { class: "hero-metric-value", "{format_vnd(summary.total_paid)}" }
                        }
                    }

                    div { class: "progress-track",
                        div { class: "progress-fill", style: "width: {pct:.0}%;" }
                    }
                    div { style: "font-size: 12px; opacity: 0.88; margin-top: 6px; text-align: right;",
                        "Đã hoàn thành {pct:.0}%"
                    }
                }

                // Itemized semesters
                if summary.items.is_empty() {
                    div { class: "card empty-state", "Không có khoản học phí nào." }
                } else {
                    for item in &summary.items {
                        {
                            let rem = item.remaining();
                            let paid_off = item.is_complete || rem <= 0.0;
                            rsx! {
                                div { key: "{item.id}-{item.semester_name}", class: "card",
                                    div { class: "row",
                                        div {
                                            div { style: "font-weight: 700; font-size: 15px;",
                                                if item.semester_name.is_empty() {
                                                    "Khoản thu #{item.id}"
                                                } else {
                                                    "{item.semester_name}"
                                                }
                                            }
                                            if !item.period_name.is_empty() {
                                                div { class: "muted", "{item.period_name}" }
                                            }
                                        }
                                        if paid_off {
                                            span { class: "pill pill-green", "Đã nộp đủ" }
                                        } else {
                                            span { class: "pill pill-red", "Còn nợ" }
                                        }
                                    }

                                    div { class: "row", style: "margin-top: 10px; font-size: 14px;",
                                        span { class: "muted", "Phải nộp:" }
                                        span { style: "font-weight: 700;", "{format_vnd(item.amount)}" }
                                    }
                                    div { class: "row", style: "margin-top: 4px; font-size: 14px;",
                                        span { class: "muted", "Đã nộp:" }
                                        span { style: "font-weight: 700; color: var(--green);",
                                            "{format_vnd(item.amount_paid)}"
                                        }
                                    }
                                    if rem > 0.0 {
                                        div { class: "row", style: "margin-top: 4px; font-size: 14px;",
                                            span { class: "muted", "Còn lại:" }
                                            span { style: "font-weight: 700; color: var(--red);",
                                                "{format_vnd(rem)}"
                                            }
                                        }
                                    }

                                    if !item.details.is_empty() {
                                        div { style: "border-top: 1px solid var(--border); margin-top: 10px; padding-top: 8px; display: flex; flex-direction: column; gap: 6px;",
                                            for d in &item.details {
                                                {
                                                    let detail_amount = if d.total_amount > 0.0 {
                                                        d.total_amount
                                                    } else {
                                                        d.amount
                                                    };
                                                    let formatted_amount = format_vnd(detail_amount);
                                                    rsx! {
                                                        div { class: "row", style: "font-size: 13px;",
                                                            div {
                                                                div { "{d.fee_name}" }
                                                                if !d.note.is_empty() {
                                                                    div { class: "muted", style: "font-size: 11px;", "{d.note}" }
                                                                }
                                                            }
                                                            span { style: "font-weight: 600; white-space: nowrap;",
                                                                "{formatted_amount}"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    if !item.note.is_empty() {
                                        div { class: "muted", style: "margin-top: 8px; font-size: 12px;",
                                            "Ghi chú: {item.note}"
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
