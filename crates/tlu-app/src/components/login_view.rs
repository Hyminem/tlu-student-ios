use dioxus::prelude::*;
use tlu_core::DEFAULT_TLU_BASE_URL;

use crate::components::icons::{GeminiSparkle, IconMoon, IconSun};
use crate::state::AppState;

#[component]
pub fn LoginView() -> Element {
    let mut state = use_context::<AppState>();

    let mut username = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut base_url = use_signal(|| DEFAULT_TLU_BASE_URL.to_string());
    let mut show_advanced = use_signal(|| false);
    let mut direct_to_reg = use_signal(|| !state.pinned_courses.read().is_empty());

    let loading = *state.loading.read();
    let dark = *state.dark_mode.read();
    let err = state.error_banner.read().clone();
    let saved_list = state.saved_accounts.read().clone();
    let rush_login = *direct_to_reg.read();

    let can_submit = !username.read().trim().is_empty() && !password.read().is_empty() && !loading;

    rsx! {
        div { class: "login-wrap",
            div { class: "row", style: "justify-content: flex-end;",
                button {
                    class: "circle-btn",
                    title: "Đổi giao diện Sáng/Tối",
                    onclick: move |_| state.dark_mode.set(!dark),
                    if dark { IconSun { size: 17 } } else { IconMoon { size: 17 } }
                }
            }

            div { class: "login-hero",
                div { class: "login-sparkle-orb",
                    GeminiSparkle { size: 36 }
                }
                h1 { class: "login-title", "TLU Student" }
                p { class: "muted", style: "margin: 0; font-size: 14px;",
                    "Cổng học tập sinh viên • ĐH Thủy Lợi"
                }
            }

            if !saved_list.is_empty() {
                div { class: "card", style: "display: flex; flex-direction: column; gap: 10px; padding: 16px;",
                    div { class: "row",
                        span { style: "font-weight: 600; font-size: 14px;",
                            "Tài khoản đã lưu ({saved_list.len()})"
                        }
                        span { class: "muted", style: "font-size: 11.5px;",
                            "Chạm để đăng nhập nhanh"
                        }
                    }

                    for acc in &saved_list {
                        {
                            let acc_click = acc.clone();
                            let del_code = acc.student_code.clone();
                            let del_url = acc.base_url.clone();
                            let host_short = acc
                                .base_url
                                .replace("https://", "")
                                .replace("http://", "");
                            let is_alt_host = !host_short.is_empty() && host_short != "sinhvien1.tlu.edu.vn";
                            rsx! {
                                div {
                                    key: "{acc.student_code}-{acc.base_url}",
                                    style: "display: flex; align-items: center; gap: 8px; background: var(--surface-2); border: 1px solid var(--border); border-radius: 14px; padding: 10px 12px;",
                                    button {
                                        disabled: loading,
                                        style: "flex: 1; min-width: 0; border: none; background: transparent; color: inherit; text-align: left; padding: 0; cursor: pointer;",
                                        onclick: move |_| {
                                            let target = acc_click.clone();
                                            let direct = *direct_to_reg.read();
                                            spawn(async move {
                                                state.switch_to_saved_account(target, direct).await;
                                            });
                                        },
                                        div { style: "font-weight: 600; font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;",
                                            if !acc.student_name.is_empty() {
                                                "{acc.student_name}"
                                            } else {
                                                "{acc.student_code}"
                                            }
                                        }
                                        div { class: "muted", style: "font-size: 12px; margin-top: 2px;",
                                            if !acc.class_name.is_empty() {
                                                "{acc.class_name} • {acc.student_code}"
                                            } else {
                                                "MSV: {acc.student_code}"
                                            }
                                            if is_alt_host {
                                                " • {host_short}"
                                            }
                                        }
                                    }
                                    button {
                                        class: "chip",
                                        style: "padding: 4px 8px; font-size: 11.5px; color: var(--red);",
                                        title: "Xóa tài khoản này khỏi danh sách",
                                        onclick: move |_| {
                                            state.remove_saved_account_entry(del_code.clone(), del_url.clone());
                                        },
                                        "✕"
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div { class: "card", style: "display: flex; flex-direction: column; gap: 14px; padding: 20px;",
                if !saved_list.is_empty() {
                    div { style: "font-weight: 600; font-size: 14px;",
                        "Thêm / Đăng nhập tài khoản khác"
                    }
                }

                if let Some(msg) = err {
                    div { class: "banner banner-error", "{msg}" }
                }

                div {
                    label { class: "muted", style: "display: block; margin-bottom: 6px; font-weight: 600;",
                        "Mã sinh viên"
                    }
                    input {
                        class: "input",
                        r#type: "text",
                        placeholder: "Nhập mã sinh viên",
                        value: "{username}",
                        oninput: move |e| username.set(e.value()),
                    }
                }

                div {
                    label { class: "muted", style: "display: block; margin-bottom: 6px; font-weight: 600;",
                        "Mật khẩu"
                    }
                    input {
                        class: "input",
                        r#type: "password",
                        placeholder: "Mật khẩu cổng sinhvien1.tlu.edu.vn",
                        value: "{password}",
                        oninput: move |e| password.set(e.value()),
                    }
                }

                div {
                    button {
                        style: "border: none; background: transparent; color: var(--accent); font-size: 13px; font-weight: 500; padding: 2px 0; cursor: pointer;",
                        onclick: move |_| {
                            let cur = *show_advanced.read();
                            show_advanced.set(!cur);
                        },
                        if *show_advanced.read() { "Ẩn chọn cổng đăng nhập" } else { "Đổi cổng đăng nhập (tuỳ chọn)" }
                    }
                    if *show_advanced.read() {
                        div { style: "display: flex; flex-direction: column; gap: 8px; margin-top: 8px;",
                            div { class: "row-wrap",
                                button {
                                    class: if base_url.read().contains("sinhvien1") { "chip active" } else { "chip" },
                                    style: "padding: 5px 10px; font-size: 12px;",
                                    onclick: move |_| base_url.set("https://sinhvien1.tlu.edu.vn".to_string()),
                                    "sinhvien1.tlu.edu.vn"
                                }
                                button {
                                    class: if base_url.read().contains("//sv.tlu") { "chip active" } else { "chip" },
                                    style: "padding: 5px 10px; font-size: 12px;",
                                    onclick: move |_| base_url.set("https://sv.tlu.edu.vn".to_string()),
                                    "sv.tlu.edu.vn"
                                }
                            }
                            input {
                                class: "input",
                                value: "{base_url}",
                                oninput: move |e| base_url.set(e.value()),
                            }
                            div { class: "muted", style: "font-size: 11.5px; line-height: 1.4;",
                                "Lưu ý: sv.tlu.edu.vn có thể dùng mật khẩu khác với sinhvien1.tlu.edu.vn."
                            }
                        }
                    }
                }

                button {
                    class: if rush_login { "chip active" } else { "chip" },
                    style: "width: 100%; justify-content: center; padding: 9px 12px; font-size: 12.5px;",
                    onclick: move |_| direct_to_reg.set(!rush_login),
                    if rush_login {
                        "✓ Vào thẳng đăng ký môn (bỏ qua tải lịch/điểm)"
                    } else {
                        "Vào thẳng đăng ký môn khi cổng nghẽn"
                    }
                }

                button {
                    class: "btn-primary",
                    disabled: !can_submit,
                    onclick: move |_| {
                        let u = username.read().clone();
                        let p = password.read().clone();
                        let url = base_url.read().clone();
                        let direct = *direct_to_reg.read();
                        spawn(async move {
                            state.login_and_load(url, u, p, direct).await;
                        });
                    },
                    if loading {
                        "Đang đăng nhập..."
                    } else if rush_login {
                        "Đăng nhập & Săn môn ngay"
                    } else {
                        "Đăng nhập"
                    }
                }
            }

            div { style: "text-align: center; display: flex; flex-direction: column; gap: 6px;",
                p { class: "muted", style: "font-size: 12px; margin: 0; line-height: 1.45;",
                    "Ứng dụng độc lập hỗ trợ sinh viên, kết nối trực tiếp từ iPhone tới sinhvien1.tlu.edu.vn."
                }
                button {
                    style: "border: none; background: transparent; color: var(--accent); font-size: 12.5px; font-weight: 500; cursor: pointer; padding: 4px;",
                    onclick: move |_| state.show_legal_sheet.set(true),
                    "Chính sách quyền riêng tư & Giới thiệu"
                }
            }
        }
    }
}
