use dioxus::prelude::*;
use tlu_core::format_vnd;

use crate::components::icons::{GeminiSparkle, IconWallet};
use crate::state::AppState;

#[component]
pub fn TuitionView() -> Element {
    let state = use_context::<AppState>();
    let tuition = state.tuition.read().clone();

    match tuition {
        None => rsx! {
            div { class: "card empty-state",
                IconWallet { size: 32 }
                div { style: "font-weight: 600; color: var(--text); font-size: 16px;",
                    "Chưa có dữ liệu học phí"
                }
                div { class: "muted",
                    "Nhấn nút tải lại ở góc trên để cập nhật công nợ học phí."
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
                div { class: "gm-hero",
                    div { class: "gm-hero-eyebrow",
                        GeminiSparkle { size: 15 }
                        "Số tiền còn phải nộp"
                    }
                    div { class: "gm-hero-value", "{format_vnd(summary.remaining_amount)}" }

                    div { class: "gm-hero-stats",
                        div {
                            div { class: "gm-stat-label", "Tổng phải nộp" }
                            div { class: "gm-stat-value", "{format_vnd(summary.total_payable)}" }
                        }
                        div {
                            div { class: "gm-stat-label", "Đã thanh toán" }
                            div { class: "gm-stat-value", style: "color: var(--green);",
                                "{format_vnd(summary.total_paid)}"
                            }
                        }
                    }

                    div { class: "progress-track",
                        div { class: "progress-fill", style: "width: {pct:.0}%;" }
                    }
                    div { class: "muted", style: "font-size: 12px; margin-top: 6px; text-align: right;",
                        "Đã hoàn thành {pct:.0}%"
                    }
                }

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
                                            div { style: "font-weight: 600; font-size: 15.5px;",
                                                if item.semester_name.is_empty() {
                                                    "Khoản thu #{item.id}"
                                                } else {
                                                    "{item.semester_name}"
                                                }
                                            }
                                            if !item.period_name.is_empty() {
                                                div { class: "muted", style: "font-size: 12.5px;", "{item.period_name}" }
                                            }
                                        }
                                        if paid_off {
                                            span { class: "pill pill-green", "Đã nộp đủ" }
                                        } else {
                                            span { class: "pill pill-red", "Còn nợ" }
                                        }
                                    }

                                    div { class: "divider-item", style: "display: flex; flex-direction: column; gap: 6px;",
                                        div { class: "row", style: "font-size: 14px;",
                                            span { class: "muted", "Phải nộp" }
                                            span { style: "font-weight: 600; font-variant-numeric: tabular-nums;",
                                                "{format_vnd(item.amount)}"
                                            }
                                        }
                                        div { class: "row", style: "font-size: 14px;",
                                            span { class: "muted", "Đã nộp" }
                                            span { style: "font-weight: 600; color: var(--green); font-variant-numeric: tabular-nums;",
                                                "{format_vnd(item.amount_paid)}"
                                            }
                                        }
                                        if rem > 0.0 {
                                            div { class: "row", style: "font-size: 14px;",
                                                span { class: "muted", "Còn lại" }
                                                span { style: "font-weight: 700; color: var(--red); font-variant-numeric: tabular-nums;",
                                                    "{format_vnd(rem)}"
                                                }
                                            }
                                        }
                                    }

                                    if !item.details.is_empty() {
                                        div { class: "divider-item", style: "display: flex; flex-direction: column; gap: 8px;",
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
                                                                    div { class: "muted", style: "font-size: 11.5px;", "{d.note}" }
                                                                }
                                                            }
                                                            span { style: "font-weight: 600; white-space: nowrap; font-variant-numeric: tabular-nums;",
                                                                "{formatted_amount}"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    if !item.note.is_empty() {
                                        div { class: "muted", style: "margin-top: 10px; font-size: 12px;",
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
