use dioxus::prelude::*;
use tlu_core::DEFAULT_TLU_BASE_URL;

use crate::state::AppState;

#[component]
pub fn LoginView() -> Element {
    let state = use_context::<AppState>();
    let mut username = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut base_url = use_signal(|| DEFAULT_TLU_BASE_URL.to_string());
    let mut show_advanced = use_signal(|| false);

    let loading = *state.loading.read();
    let err = state.error_banner.read().clone();

    let can_submit = !username.read().trim().is_empty() && !password.read().is_empty() && !loading;

    rsx! {
        div { class: "login-wrap",
            div { style: "text-align: center;",
                div { class: "brand-badge", "TLU" }
                h1 { style: "margin: 0; font-size: 24px; font-weight: 800;", "TLU Student" }
                p { class: "muted", style: "margin: 6px 0 0;",
                    "Cổng sinh viên ĐH Thủy Lợi • Viết bằng Rust cho iOS"
                }
            }

            div { class: "card", style: "display: flex; flex-direction: column; gap: 12px;",
                if let Some(msg) = err {
                    div { class: "banner banner-error", "{msg}" }
                }

                div {
                    label { class: "muted", style: "display: block; margin-bottom: 5px; font-weight: 600;",
                        "Mã sinh viên"
                    }
                    input {
                        class: "input",
                        r#type: "text",
                        placeholder: "VD: 2454084153",
                        value: "{username}",
                        oninput: move |e| username.set(e.value()),
                    }
                }

                div {
                    label { class: "muted", style: "display: block; margin-bottom: 5px; font-weight: 600;",
                        "Mật khẩu"
                    }
                    input {
                        class: "input",
                        r#type: "password",
                        placeholder: "Nhập mật khẩu sinhvien1.tlu.edu.vn",
                        value: "{password}",
                        oninput: move |e| password.set(e.value()),
                    }
                }

                div {
                    button {
                        style: "border: none; background: transparent; color: var(--accent); font-size: 12px; font-weight: 600; padding: 0; cursor: pointer;",
                        onclick: move |_| {
                            let cur = *show_advanced.read();
                            show_advanced.set(!cur);
                        },
                        if *show_advanced.read() { "▾ Ẩn tùy chọn máy chủ" } else { "▸ Tùy chọn máy chủ (dự phòng)" }
                    }
                    if *show_advanced.read() {
                        input {
                            class: "input",
                            style: "margin-top: 8px; font-size: 13px;",
                            value: "{base_url}",
                            oninput: move |e| base_url.set(e.value()),
                        }
                    }
                }

                button {
                    class: "btn-primary",
                    disabled: !can_submit,
                    onclick: move |_| {
                        let u = username.read().clone();
                        let p = password.read().clone();
                        let url = base_url.read().clone();
                        spawn(async move {
                            state.login_and_load(url, u, p).await;
                        });
                    },
                    if loading { "Đang kết nối sinhvien1.tlu.edu.vn..." } else { "Đăng nhập" }
                }

                button {
                    class: "btn-secondary",
                    onclick: move |_| state.load_demo(),
                    "Dùng thử giao diện (Chế độ Demo)"
                }
            }

            p { class: "muted", style: "text-align: center; font-size: 12px; margin: 0;",
                "Kết nối trực tiếp HTTPS tới sinhvien1.tlu.edu.vn từ thiết bị của bạn. Không qua máy chủ trung gian."
            }
        }
    }
}
