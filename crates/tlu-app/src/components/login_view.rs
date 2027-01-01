use dioxus::prelude::*;

use crate::components::icons::{GeminiSparkle, IconMoon, IconRefresh, IconSun};
use crate::state::AppState;

#[component]
pub fn LoginView() -> Element {
    let mut state = use_context::<AppState>();

    let mut username = use_signal(|| state.prefill_username.read().clone());
    let mut password = use_signal(|| state.prefill_password.read().clone());
    let mut captcha = use_signal(String::new);
    let mut direct_to_reg = use_signal(|| !state.pinned_courses.read().is_empty());

    // Keep local inputs synced when a saved account or expired session pre-fills credentials
    use_effect(move || {
        let pu = state.prefill_username.read().clone();
        let pp = state.prefill_password.read().clone();
        if !pu.is_empty() && *username.peek() != pu {
            username.set(pu);
        }
        if !pp.is_empty() && *password.peek() != pp {
            password.set(pp);
        }
    });

    // Automatically load CAPTCHA image once when LoginView mounts
    let mut captcha_requested = use_signal(|| false);
    use_effect(move || {
        if *captcha_requested.peek() {
            return;
        }
        captcha_requested.set(true);
        if state.login_challenge.peek().is_none() {
            spawn(async move {
                state.refresh_login_challenge().await;
            });
        }
    });

    let loading = *state.loading.read();
    let cap_loading = *state.captcha_loading.read();
    let dark = *state.dark_mode.read();
    let err = state.error_banner.read().clone();
    let toast = state.toast_message.read().clone();
    let saved_list = state.saved_accounts.read().clone();
    let challenge = state.login_challenge.read().clone();
    let rush_login = *direct_to_reg.read();

    let can_submit = !username.read().trim().is_empty()
        && !password.read().is_empty()
        && !captcha.read().trim().is_empty()
        && challenge.is_some()
        && !loading;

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
                    "Cổng thông tin sinh viên • sv.tlu.edu.vn"
                }
            }

            if !saved_list.is_empty() {
                div { class: "card", style: "display: flex; flex-direction: column; gap: 10px; padding: 16px;",
                    div { class: "row",
                        span { style: "font-weight: 600; font-size: 14px;",
                            "Tài khoản đã lưu ({saved_list.len()})"
                        }
                        span { class: "muted", style: "font-size: 11.5px;",
                            "Chạm để điền nhanh"
                        }
                    }

                    for acc in &saved_list {
                        {
                            let acc_u = acc.student_code.clone();
                            let acc_p = acc.password.clone();
                            let del_code = acc.student_code.clone();
                            let del_url = acc.base_url.clone();
                            let is_picked = username.read().eq_ignore_ascii_case(&acc.student_code);
                            rsx! {
                                div {
                                    key: "{acc.student_code}-{acc.base_url}",
                                    style: if is_picked {
                                        "display: flex; align-items: center; gap: 8px; background: var(--accent-soft); border: 1px solid var(--accent); border-radius: 14px; padding: 10px 12px;"
                                    } else {
                                        "display: flex; align-items: center; gap: 8px; background: var(--surface-2); border: 1px solid var(--border); border-radius: 14px; padding: 10px 12px;"
                                    },
                                    button {
                                        disabled: loading,
                                        style: "flex: 1; min-width: 0; border: none; background: transparent; color: inherit; text-align: left; padding: 0; cursor: pointer;",
                                        onclick: move |_| {
                                            username.set(acc_u.clone());
                                            password.set(acc_p.clone());
                                            captcha.set(String::new());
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
                if let Some(msg) = err {
                    div { class: "banner banner-error", "{msg}" }
                }
                if let Some(msg) = toast {
                    div { class: "banner banner-info", style: "font-size: 12.5px;", "{msg}" }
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
                        placeholder: "Mật khẩu cổng sv.tlu.edu.vn",
                        value: "{password}",
                        oninput: move |e| password.set(e.value()),
                    }
                }

                div {
                    label { class: "muted", style: "display: block; margin-bottom: 6px; font-weight: 600;",
                        "Mã xác thực (CAPTCHA)"
                    }
                    div { style: "display: flex; align-items: center; gap: 8px;",
                        input {
                            class: "input",
                            style: "flex: 1; min-width: 0; letter-spacing: 2px; font-weight: 600;",
                            r#type: "text",
                            placeholder: "Nhập mã",
                            value: "{captcha}",
                            oninput: move |e| captcha.set(e.value()),
                        }
                        if let Some(ref ch) = challenge {
                            img {
                                src: "{ch.captcha_data_uri}",
                                alt: "Mã xác thực sv.tlu.edu.vn",
                                style: "height: 44px; min-width: 112px; border-radius: 12px; background: #ffffff; border: 1px solid var(--border); object-fit: contain; padding: 2px;",
                            }
                        } else {
                            div {
                                style: "height: 44px; min-width: 112px; border-radius: 12px; background: var(--surface-2); border: 1px solid var(--border); display: flex; align-items: center; justify-content: center; font-size: 11.5px; color: var(--text-muted);",
                                if cap_loading { "Đang tải..." } else { "Chưa có mã" }
                            }
                        }
                        button {
                            class: "circle-btn",
                            title: "Tải lại mã xác thực",
                            disabled: cap_loading,
                            onclick: move |_| {
                                captcha.set(String::new());
                                spawn(async move {
                                    state.refresh_login_challenge().await;
                                });
                            },
                            IconRefresh { size: 16, spinning: cap_loading }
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
                        let c = captcha.read().clone();
                        let direct = *direct_to_reg.read();
                        captcha.set(String::new());
                        spawn(async move {
                            state.login_and_load(u, p, c, direct).await;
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
                    "Ứng dụng độc lập hỗ trợ sinh viên, kết nối trực tiếp từ iPhone tới sv.tlu.edu.vn."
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
