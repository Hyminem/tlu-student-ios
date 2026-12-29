use dioxus::prelude::*;

use crate::components::icons::IconShield;
use crate::state::AppState;

/// In-app Privacy Policy, Independent Utility Disclaimer, and On-Device Data Deletion modal
/// (App Store Review Guidelines 5.1.1, 5.1.1(v), and 5.2.1).
#[component]
pub fn LegalSheet() -> Element {
    let mut state = use_context::<AppState>();
    let mut confirm_wipe = use_signal(|| false);

    let is_auth = *state.is_authenticated.read();
    let confirming = *confirm_wipe.read();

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
                    "TLU Student • Phiên bản 1.0.1"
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
                        li { "Phiên đăng nhập, danh sách môn đã ghim và bộ nhớ đệm ngoại tuyến chỉ được lưu cục bộ trên iPhone của bạn. Mật khẩu không được ghi xuống bộ nhớ máy." }
                        li { "Quyền thông báo chỉ dùng để nhắc lịch thi (trước 3 ngày) và lịch học (trước 30 phút) cục bộ trên thiết bị." }
                    }
                }

                if is_auth {
                    div { class: "divider-item",
                        div { style: "font-weight: 600; font-size: 14px; margin-bottom: 4px;",
                            "Quản lý dữ liệu trên thiết bị"
                        }
                        p { class: "muted", style: "margin: 0 0 10px; font-size: 12.5px; line-height: 1.45;",
                            "Bạn có thể xóa toàn bộ phiên đăng nhập, danh sách môn đã ghim, bộ nhớ đệm và lịch nhắc thông báo đã lưu trên iPhone bất cứ lúc nào."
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
