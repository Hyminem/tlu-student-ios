use dioxus::prelude::*;
use tlu_core::{clear_logs, export_logs_text, get_logs, LogCategory, LogEntry, LogLevel};

use crate::components::icons::IconShield;
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogFilter {
    All,
    ErrorsOnly,
    Registration,
}

/// In-app Privacy Policy, Independent Utility Disclaimer, Diagnostics Log, and On-Device Data Deletion modal
/// (App Store Review Guidelines 5.1.1, 5.1.1(v), and 5.2.1).
#[component]
pub fn LegalSheet() -> Element {
    let mut state = use_context::<AppState>();
    let mut confirm_wipe = use_signal(|| false);
    let mut show_logs = use_signal(|| false);
    let mut log_filter = use_signal(|| LogFilter::All);
    let mut logs = use_signal(get_logs);
    let mut show_export_box = use_signal(|| false);
    let mut copy_status = use_signal(|| Option::<String>::None);

    let is_auth = *state.is_authenticated.read();
    let confirming = *confirm_wipe.read();
    let logs_open = *show_logs.read();
    let active_filter = *log_filter.read();
    let all_logs = logs.read().clone();

    let filtered_logs: Vec<LogEntry> = all_logs
        .iter()
        .filter(|e| match active_filter {
            LogFilter::All => true,
            LogFilter::ErrorsOnly => matches!(e.level, LogLevel::Error | LogLevel::Warn),
            LogFilter::Registration => e.category == LogCategory::Reg,
        })
        .cloned()
        .collect();

    let err_count = all_logs
        .iter()
        .filter(|e| matches!(e.level, LogLevel::Error | LogLevel::Warn))
        .count();
    let export_text = export_logs_text(&filtered_logs);

    rsx! {
        div {
            class: "modal-backdrop",
            onclick: move |_| {
                confirm_wipe.set(false);
                state.show_legal_sheet.set(false);
            },
            div {
                class: "modal-sheet",
                onclick: move |e| e.stop_propagation(),

                div { class: "row",
                    div { class: "row-start",
                        IconShield { size: 18 }
                        span { style: "font-weight: 700; font-size: 16px;",
                            "Thông tin & Quyền riêng tư"
                        }
                    }
                    button {
                        class: "chip",
                        style: "padding: 5px 12px; font-size: 12.5px;",
                        onclick: move |_| {
                            confirm_wipe.set(false);
                            state.show_legal_sheet.set(false);
                        },
                        "Đóng"
                    }
                }

                div { class: "muted", style: "font-size: 12.5px; margin-top: 4px;",
                    "TLU Student • Phiên bản 1.0.3"
                }

                div { class: "divider-item", style: "margin-top: 12px;",
                    div { style: "font-weight: 600; font-size: 14px; margin-bottom: 4px;",
                        "Tuyên bố ứng dụng độc lập"
                    }
                    p { class: "muted", style: "margin: 0; font-size: 13px; line-height: 1.5;",
                        "TLU Student là ứng dụng tiện ích độc lập hỗ trợ sinh viên tra cứu lịch học, lịch thi, học phí, kết quả học tập và đăng ký tín chỉ. Ứng dụng không trực thuộc và không đại diện chính thức cho Trường Đại học Thủy Lợi."
                    }
                }

                div { class: "divider-item",
                    div { style: "font-weight: 600; font-size: 14px; margin-bottom: 4px;",
                        "Chính sách quyền riêng tư"
                    }
                    ul { style: "margin: 0; padding-left: 18px; color: var(--text-2); font-size: 13px; line-height: 1.55; display: flex; flex-direction: column; gap: 5px;",
                        li { "Mọi kết nối đều đi trực tiếp từ thiết bị của bạn tới cổng sinhvien1.tlu.edu.vn qua giao thức HTTPS, không qua máy chủ trung gian." }
                        li { "Ứng dụng không thu thập, không phân tích, không chia sẻ và không bán bất kỳ dữ liệu cá nhân nào cho bên thứ ba." }
                        li { "Thông tin tài khoản, phiên đăng nhập, danh sách môn đã ghim, bộ nhớ đệm và nhật ký chẩn đoán chỉ lưu cục bộ trong hộp cát của ứng dụng trên iPhone (để tự xin lại phiên khi cổng trường reset). Mật khẩu và token không bao giờ bị ghi vào nhật ký." }
                        li { "Quyền thông báo chỉ dùng để nhắc lịch thi (trước 3 ngày) và lịch học hôm nay/ngày mai (trước 30 phút) cục bộ trên thiết bị." }
                    }
                }

                // ============================================================
                // Nhật ký chẩn đoán sự cố (ẩn gọn mặc định, mở khi cần phân tích lỗi)
                // ============================================================
                div { class: "divider-item",
                    div { class: "row",
                        div {
                            div { style: "font-weight: 600; font-size: 14px;",
                                "Nhật ký chẩn đoán"
                            }
                            div { class: "muted", style: "font-size: 12px; margin-top: 2px;",
                                "{all_logs.len()} sự kiện • {err_count} lỗi/cảnh báo (lưu cục bộ trên máy)"
                            }
                        }
                        button {
                            class: if logs_open { "chip active" } else { "chip" },
                            style: "padding: 5px 11px; font-size: 12px;",
                            onclick: move |_| {
                                let next = !logs_open;
                                if next {
                                    logs.set(get_logs());
                                    copy_status.set(None);
                                }
                                show_logs.set(next);
                            },
                            if logs_open { "Ẩn" } else { "Xem nhật ký" }
                        }
                    }

                    if logs_open {
                        div { style: "margin-top: 10px; display: flex; flex-direction: column; gap: 10px;",
                            div { class: "row-wrap",
                                button {
                                    class: if active_filter == LogFilter::All { "chip active" } else { "chip" },
                                    style: "padding: 5px 10px; font-size: 12px;",
                                    onclick: move |_| log_filter.set(LogFilter::All),
                                    "Tất cả ({all_logs.len()})"
                                }
                                button {
                                    class: if active_filter == LogFilter::ErrorsOnly { "chip active" } else { "chip" },
                                    style: "padding: 5px 10px; font-size: 12px;",
                                    onclick: move |_| log_filter.set(LogFilter::ErrorsOnly),
                                    "Lỗi/Cảnh báo ({err_count})"
                                }
                                button {
                                    class: if active_filter == LogFilter::Registration { "chip active" } else { "chip" },
                                    style: "padding: 5px 10px; font-size: 12px;",
                                    onclick: move |_| log_filter.set(LogFilter::Registration),
                                    "Đăng ký môn"
                                }
                            }

                            div { class: "row-wrap",
                                {
                                    let text_to_copy = export_text.clone();
                                    rsx! {
                                        button {
                                            class: "chip",
                                            style: "padding: 6px 11px; font-size: 12px;",
                                            onclick: move |_| {
                                                let escaped = serde_json::to_string(&text_to_copy).unwrap_or_else(|_| "\"\"".to_string());
                                                let js = format!(
                                                    r#"(function(){{
                                                        const txt = {escaped};
                                                        if (navigator.clipboard && navigator.clipboard.writeText) {{
                                                            navigator.clipboard.writeText(txt).catch(function(){{}});
                                                        }}
                                                        try {{
                                                            const ta = document.createElement('textarea');
                                                            ta.value = txt;
                                                            ta.style.position = 'fixed';
                                                            ta.style.opacity = '0';
                                                            document.body.appendChild(ta);
                                                            ta.focus();
                                                            ta.select();
                                                            document.execCommand('copy');
                                                            document.body.removeChild(ta);
                                                        }} catch (e) {{}}
                                                    }})()"#
                                                );
                                                let _ = dioxus::document::eval(&js);
                                                copy_status.set(Some("Đã sao chép nhật ký vào bộ nhớ tạm.".to_string()));
                                            },
                                            "Sao chép nhật ký"
                                        }
                                    }
                                }
                                button {
                                    class: if *show_export_box.read() { "chip active" } else { "chip" },
                                    style: "padding: 6px 11px; font-size: 12px;",
                                    onclick: move |_| {
                                        let cur = *show_export_box.read();
                                        show_export_box.set(!cur);
                                    },
                                    if *show_export_box.read() { "Ẩn văn bản" } else { "Dạng văn bản" }
                                }
                                button {
                                    class: "chip",
                                    style: "padding: 6px 11px; font-size: 12px;",
                                    onclick: move |_| {
                                        logs.set(get_logs());
                                        copy_status.set(None);
                                    },
                                    "Làm mới"
                                }
                                button {
                                    class: "chip",
                                    style: "padding: 6px 11px; font-size: 12px; color: var(--red);",
                                    onclick: move |_| {
                                        clear_logs();
                                        logs.set(Vec::new());
                                        copy_status.set(Some("Đã xóa toàn bộ nhật ký.".to_string()));
                                    },
                                    "Xóa log"
                                }
                            }

                            if let Some(ref msg) = *copy_status.read() {
                                div { class: "muted", style: "font-size: 12px; color: var(--green);",
                                    "{msg}"
                                }
                            }

                            if *show_export_box.read() {
                                textarea {
                                    readonly: true,
                                    rows: "8",
                                    style: "width: 100%; box-sizing: border-box; background: var(--bg); color: var(--text-2); border: 1px solid var(--border); border-radius: 12px; padding: 10px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; line-height: 1.45;",
                                    value: "{export_text}",
                                }
                            } else if filtered_logs.is_empty() {
                                div { class: "muted", style: "font-size: 12.5px; padding: 8px 0;",
                                    "Chưa có bản ghi nào trong mục này."
                                }
                            } else {
                                div {
                                    style: "background: var(--bg); border: 1px solid var(--border); border-radius: 14px; padding: 10px; max-height: 240px; overflow-y: auto; display: flex; flex-direction: column; gap: 8px;",
                                    for entry in &filtered_logs {
                                        {
                                            let lvl_cls = match entry.level {
                                                LogLevel::Error => "pill pill-red",
                                                LogLevel::Warn => "pill pill-amber",
                                                LogLevel::Info => "pill pill-gray",
                                            };
                                            rsx! {
                                                div {
                                                    key: "log-{entry.id}",
                                                    style: "border-bottom: 1px solid var(--border); padding-bottom: 7px; font-size: 11.5px; line-height: 1.4;",
                                                    div { class: "row", style: "gap: 6px; margin-bottom: 3px;",
                                                        div { class: "row-start", style: "gap: 5px;",
                                                            span { class: "{lvl_cls}", style: "padding: 1px 6px; font-size: 10px;",
                                                                "{entry.level.label()}"
                                                            }
                                                            span { class: "pill pill-blue", style: "padding: 1px 6px; font-size: 10px;",
                                                                "{entry.category.tag()}"
                                                            }
                                                        }
                                                        span { class: "muted", style: "font-size: 10.5px; font-variant-numeric: tabular-nums;",
                                                            "{entry.time_label}"
                                                        }
                                                    }
                                                    div { style: "font-weight: 600; color: var(--text); word-break: break-word;",
                                                        "{entry.message}"
                                                    }
                                                    if !entry.detail.is_empty() {
                                                        div {
                                                            class: "muted",
                                                            style: "margin-top: 2px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10.5px; word-break: break-all;",
                                                            "{entry.detail}"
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

                if is_auth {
                    div { class: "divider-item",
                        div { style: "font-weight: 600; font-size: 14px; margin-bottom: 4px;",
                            "Quản lý dữ liệu trên thiết bị"
                        }
                        p { class: "muted", style: "margin: 0 0 10px; font-size: 12.5px; line-height: 1.45;",
                            "Bạn có thể xóa toàn bộ phiên đăng nhập, danh sách môn đã ghim, bộ nhớ đệm, nhật ký và lịch nhắc thông báo đã lưu trên iPhone bất cứ lúc nào."
                        }
                        if !confirming {
                            button {
                                class: "btn-secondary",
                                style: "color: var(--red); border-color: var(--red-soft); background: var(--red-soft);",
                                onclick: move |_| confirm_wipe.set(true),
                                "Xóa toàn bộ dữ liệu trên máy & Đăng xuất"
                            }
                        } else {
                            div { class: "card", style: "background: var(--red-soft); border-color: transparent; padding: 12px; display: flex; flex-direction: column; gap: 8px;",
                                div { style: "font-size: 13px; font-weight: 600; color: var(--red);",
                                    "Xác nhận xóa toàn bộ dữ liệu cục bộ trên iPhone?"
                                }
                                div { class: "row", style: "gap: 8px;",
                                    button {
                                        class: "btn-secondary",
                                        style: "flex: 1;",
                                        onclick: move |_| confirm_wipe.set(false),
                                        "Hủy"
                                    }
                                    button {
                                        class: "btn-primary",
                                        style: "flex: 1; background: var(--red); color: #fff;",
                                        onclick: move |_| {
                                            confirm_wipe.set(false);
                                            state.delete_all_data_and_logout();
                                        },
                                        "Xóa ngay"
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
