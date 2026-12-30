use chrono::Utc;
use dioxus::prelude::*;
use tlu_core::{format_reminder_display, ReminderKind};

mod components;
mod state;

use components::{
    exam_view::ExamView,
    grades_view::GradesView,
    icons::{GeminiSparkle, IconBell, IconLogout, IconMoon, IconRefresh, IconShield, IconSun},
    legal_sheet::LegalSheet,
    login_view::LoginView,
    registration_view::RegistrationView,
    schedule_view::ScheduleView,
    tab_bar::TabBar,
    tuition_view::TuitionView,
};
use state::{AppState, AppTab};

const STYLESHEET: &str = include_str!("../assets/main.css");

fn main() {
    dioxus::launch(App);
}

#[component]
pub fn App() -> Element {
    let state = AppState::init();
    use_context_provider(|| state);

    let mut startup_loaded = use_signal(|| false);
    use_effect(move || {
        if *startup_loaded.peek() {
            return;
        }
        startup_loaded.set(true);
        if *state.is_authenticated.peek() && !*state.rush_mode.peek() {
            let tab = *state.active_tab.peek();
            spawn(async move {
                state.ensure_tab_loaded(tab).await;
            });
        }
    });

    let is_auth = *state.is_authenticated.read();
    let show_legal = *state.show_legal_sheet.read();
    let theme = if *state.dark_mode.read() {
        "dark"
    } else {
        "light"
    };

    rsx! {
        document::Meta {
            name: "viewport",
            content: "width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no, viewport-fit=cover",
        }
        style { "{STYLESHEET}" }
        div { class: "theme-root", "data-theme": "{theme}",
            if !is_auth {
                LoginView {}
            } else {
                AuthenticatedShell {}
            }
            if show_legal {
                LegalSheet {}
            }
        }
    }
}

#[component]
fn AuthenticatedShell() -> Element {
    let mut state = use_context::<AppState>();
    let mut now_utc = use_signal(Utc::now);

    // Live realtime clock tick every 30s while the notification panel is open
    use_effect(move || {
        if *state.show_notifications_panel.read() {
            now_utc.set(Utc::now());
            spawn(async move {
                while *state.show_notifications_panel.read() {
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    if *state.show_notifications_panel.read() {
                        now_utc.set(Utc::now());
                    }
                }
            });
        }
    });

    let active_tab = *state.active_tab.read();
    let user = state.user.read().clone();
    let loading = *state.loading.read();
    let dark = *state.dark_mode.read();
    let notif_enabled = *state.notifications_enabled.read();
    let show_notif = *state.show_notifications_panel.read();
    let show_accounts = *state.show_accounts_panel.read();
    let saved_accounts = state.saved_accounts.read().clone();
    let reminders = state.scheduled_reminders.read().clone();
    let err = state.error_banner.read().clone();
    let toast = state.toast_message.read().clone();
    let current_now = *now_utc.read();

    let title = match active_tab {
        AppTab::Schedule => "Lịch học",
        AppTab::Exams => "Lịch thi",
        AppTab::Registration => "Đăng ký môn",
        AppTab::Tuition => "Học phí",
        AppTab::Grades => "Học tập",
    };

    let active_student_code = user
        .as_ref()
        .map(|u| u.student_code.clone())
        .unwrap_or_default();

    let subtitle = user
        .as_ref()
        .map(|u| {
            if u.class_name.is_empty() {
                format!("{} • {}", u.full_name, u.student_code)
            } else {
                format!("{} • {} • {}", u.full_name, u.class_name, u.student_code)
            }
        })
        .unwrap_or_else(|| "Đại học Thủy Lợi".to_string());

    let exam_notif_count = reminders
        .iter()
        .filter(|r| r.kind == ReminderKind::ExamThreeDaysBefore)
        .count();
    let class_notif_count = reminders
        .iter()
        .filter(|r| r.kind == ReminderKind::ClassThirtyMinutesBefore)
        .count();

    rsx! {
        div { class: "app-shell",
            header { class: "gm-header",
                button {
                    class: "gm-brand-left",
                    style: "border: none; background: transparent; color: inherit; padding: 0; text-align: left; cursor: pointer;",
                    title: "Chuyển đổi tài khoản",
                    onclick: move |_| {
                        let next = !show_accounts;
                        if next {
                            state.show_notifications_panel.set(false);
                        }
                        state.show_accounts_panel.set(next);
                    },
                    GeminiSparkle { size: 24 }
                    div { class: "gm-title-wrap",
                        h1 { class: "gm-header-title", "{title}" }
                        div { class: "gm-header-sub",
                            "{subtitle}"
                            if !saved_accounts.is_empty() {
                                " ▾"
                            }
                        }
                    }
                }
                div { class: "header-actions",
                    button {
                        class: "circle-btn",
                        style: if notif_enabled && !reminders.is_empty() {
                            "position: relative; color: var(--accent);"
                        } else {
                            "position: relative;"
                        },
                        title: "Thông báo lịch học & lịch thi",
                        onclick: move |_| {
                            let opening = !show_notif;
                            if opening {
                                state.show_accounts_panel.set(false);
                                state.sync_notifications();
                                now_utc.set(Utc::now());
                            }
                            state.show_notifications_panel.set(opening);
                        },
                        IconBell { size: 17 }
                        if notif_enabled && !reminders.is_empty() {
                            span {
                                style: "position: absolute; top: 7px; right: 7px; width: 7px; height: 7px; border-radius: 999px; background: var(--accent-solid);",
                            }
                        }
                    }
                    button {
                        class: "circle-btn",
                        title: "Đổi giao diện Sáng/Tối",
                        onclick: move |_| state.dark_mode.set(!dark),
                        if dark {
                            IconSun { size: 17 }
                        } else {
                            IconMoon { size: 17 }
                        }
                    }
                    button {
                        class: "circle-btn",
                        title: "Tải lại mục hiện tại",
                        disabled: loading,
                        onclick: move |_| {
                            spawn(async move {
                                state.refresh_active_tab().await;
                            });
                        },
                        IconRefresh { size: 17, spinning: loading }
                    }
                    button {
                        class: "circle-btn",
                        title: "Thông tin & Quyền riêng tư",
                        onclick: move |_| state.show_legal_sheet.set(true),
                        IconShield { size: 16 }
                    }
                    button {
                        class: "circle-btn",
                        title: "Đăng xuất / Đổi tài khoản",
                        onclick: move |_| state.logout(),
                        IconLogout { size: 17 }
                    }
                }
            }

            main { class: "app-content",
                // Collapsible Native iOS Local Notifications Panel (today + tomorrow classes + upcoming exams)
                if show_notif {
                    div { class: "card", style: "background: var(--surface-2);",
                        div { class: "row",
                            div {
                                div { class: "row-start",
                                    IconBell { size: 16 }
                                    span { style: "font-weight: 600; font-size: 15px;",
                                        "Nhắc lịch tự động"
                                    }
                                }
                                div { class: "muted", style: "font-size: 12.5px; margin-top: 3px;",
                                    "Lịch học hôm nay & ngày mai (-30 phút) • Lịch thi (-3 ngày)"
                                }
                            }
                            button {
                                class: "chip",
                                style: "padding: 5px 10px; font-size: 12px;",
                                onclick: move |_| state.show_notifications_panel.set(false),
                                "Đóng"
                            }
                        }

                        div { class: "row-wrap", style: "margin-top: 10px;",
                            button {
                                class: if notif_enabled { "chip active" } else { "chip" },
                                onclick: move |_| {
                                    state.toggle_notifications();
                                    now_utc.set(Utc::now());
                                },
                                if notif_enabled {
                                    "✓ Đang bật ({reminders.len()} lịch hẹn)"
                                } else {
                                    "Bật thông báo"
                                }
                            }
                        }

                        if notif_enabled {
                            div { class: "row-wrap", style: "margin-top: 8px;",
                                span { class: "pill pill-blue", "Hôm nay & ngày mai: {class_notif_count}" }
                                span { class: "pill pill-amber", "Lịch thi: {exam_notif_count}" }
                            }

                            if reminders.is_empty() {
                                div { class: "divider-item muted", style: "font-size: 12.5px;",
                                    "Không có lịch học hôm nay/ngày mai hoặc lịch thi sắp tới."
                                }
                            } else {
                                div { class: "divider-item", style: "display: flex; flex-direction: column; gap: 10px;",
                                    for r in &reminders {
                                        {
                                            let (countdown, detail) = format_reminder_display(r, current_now);
                                            let badge_cls = match r.kind {
                                                ReminderKind::ExamThreeDaysBefore => "pill pill-amber",
                                                ReminderKind::ClassThirtyMinutesBefore => "pill pill-blue",
                                            };
                                            let heading = match r.kind {
                                                ReminderKind::ExamThreeDaysBefore => format!("Thi: {}", r.subject_name),
                                                ReminderKind::ClassThirtyMinutesBefore => r.subject_name.clone(),
                                            };
                                            rsx! {
                                                div { key: "{r.id}", style: "font-size: 12.5px;",
                                                    div { class: "row", style: "gap: 8px;",
                                                        span { style: "font-weight: 600;", "{heading}" }
                                                        span { class: "{badge_cls}", style: "white-space: nowrap; font-size: 11px;",
                                                            "{countdown}"
                                                        }
                                                    }
                                                    div { class: "muted", style: "font-size: 12px; margin-top: 2px;",
                                                        "{detail}"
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

                if let Some(msg) = err {
                    div { class: "banner banner-error",
                        span { "{msg}" }
                        button {
                            style: "border: none; background: transparent; color: inherit; font-weight: 700; cursor: pointer; padding: 4px;",
                            onclick: move |_| state.error_banner.set(None),
                            "✕"
                        }
                    }
                }
                if let Some(msg) = toast {
                    div { class: "banner banner-success",
                        span { "{msg}" }
                        button {
                            style: "border: none; background: transparent; color: inherit; font-weight: 700; cursor: pointer; padding: 4px;",
                            onclick: move |_| state.toast_message.set(None),
                            "✕"
                        }
                    }
                }

                match active_tab {
                    AppTab::Schedule => rsx! { ScheduleView {} },
                    AppTab::Exams => rsx! { ExamView {} },
                    AppTab::Registration => rsx! { RegistrationView {} },
                    AppTab::Tuition => rsx! { TuitionView {} },
                    AppTab::Grades => rsx! { GradesView {} },
                }
            }

            TabBar {}

            if show_accounts {
                div {
                    class: "modal-popup-backdrop",
                    onclick: move |_| state.show_accounts_panel.set(false),
                    div {
                        class: "modal-popup",
                        onclick: move |e| e.stop_propagation(),

                        div { class: "row",
                            div {
                                div { style: "font-weight: 700; font-size: 15.5px;",
                                    "Chuyển nhanh tài khoản"
                                }
                                div { class: "muted", style: "font-size: 12px; margin-top: 2px;",
                                    "Chạm để chuyển ngay sang tài khoản khác"
                                }
                            }
                            button {
                                class: "chip",
                                style: "padding: 5px 10px; font-size: 12px;",
                                onclick: move |_| state.show_accounts_panel.set(false),
                                "Đóng"
                            }
                        }

                        div { class: "divider-item", style: "display: flex; flex-direction: column; gap: 8px; margin-top: 12px;",
                            for acc in &saved_accounts {
                                {
                                    let is_current = acc.student_code.eq_ignore_ascii_case(&active_student_code);
                                    let acc_target = acc.clone();
                                    let del_code = acc.student_code.clone();
                                    let del_url = acc.base_url.clone();
                                    rsx! {
                                        div {
                                            key: "sw-{acc.student_code}-{acc.base_url}",
                                            style: "display: flex; align-items: center; gap: 8px; background: var(--surface-2); border: 1px solid var(--border); border-radius: 14px; padding: 10px 12px;",
                                            button {
                                                disabled: loading || is_current,
                                                style: "flex: 1; min-width: 0; border: none; background: transparent; color: inherit; text-align: left; padding: 0; cursor: pointer;",
                                                onclick: move |_| {
                                                    let target = acc_target.clone();
                                                    let rush = *state.rush_mode.read();
                                                    spawn(async move {
                                                        state.switch_to_saved_account(target, rush).await;
                                                    });
                                                },
                                                div { class: "row-start", style: "gap: 6px;",
                                                    span { style: "font-weight: 600; font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;",
                                                        if !acc.student_name.is_empty() {
                                                            "{acc.student_name}"
                                                        } else {
                                                            "{acc.student_code}"
                                                        }
                                                    }
                                                    if is_current {
                                                        span { class: "pill pill-green", style: "padding: 1px 6px; font-size: 10px;",
                                                            "Đang dùng"
                                                        }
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
                                            if !is_current {
                                                button {
                                                    class: "chip",
                                                    style: "padding: 4px 8px; font-size: 11px; color: var(--red);",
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

                            button {
                                class: "chip",
                                style: "width: 100%; justify-content: center; padding: 9px 12px; font-size: 12.5px; margin-top: 4px;",
                                onclick: move |_| state.logout(),
                                "+ Thêm / Đăng nhập tài khoản khác"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_login_screen_cleanly() {
        let html = dioxus_ssr::render_element(rsx! { App {} });
        assert!(html.contains("TLU Student"));
        assert!(html.contains("sinhvien1.tlu.edu.vn"));
        assert!(html.contains("Chính sách quyền riêng tư"));
        assert!(!html.contains("Demo"));
        assert!(!html.contains("dùng thử"));
        assert!(!html.contains("2454084153"));
    }

    #[component]
    fn FixtureTabHarness(tab: AppTab) -> Element {
        let mut state = AppState::init();
        state.load_test_fixture();
        state.active_tab.set(tab);
        use_context_provider(|| state);
        rsx! { AuthenticatedShell {} }
    }

    #[test]
    fn renders_all_five_tabs_with_fixture() {
        let schedule_html = dioxus_ssr::render_element(rsx! {
            FixtureTabHarness { tab: AppTab::Schedule }
        });
        assert!(schedule_html.contains("Lịch học"));
        assert!(schedule_html.contains("Lưới tuần"));
        assert!(!schedule_html.contains("Gửi thử"));

        let exam_html = dioxus_ssr::render_element(rsx! {
            FixtureTabHarness { tab: AppTab::Exams }
        });
        assert!(exam_html.contains("Lịch thi"));
        assert!(exam_html.contains("Học kỳ chính"));
        assert!(exam_html.contains("SBD 042"));

        let reg_html = dioxus_ssr::render_element(rsx! {
            FixtureTabHarness { tab: AppTab::Registration }
        });
        assert!(reg_html.contains("Danh sách ghim"));
        assert!(reg_html.contains("Săn môn tự động"));
        assert!(reg_html.contains("Bắt đầu săn môn"));
        assert!(reg_html.contains("Giai đoạn 1"));
        assert!(reg_html.contains("Giai đoạn 2"));
        assert!(reg_html.contains("Trùng với Lập trình hệ thống với Rust"));
        assert!(reg_html.contains("TKB tuần dự kiến"));
        assert!(reg_html.contains("timetable-grid"));

        let tuition_html = dioxus_ssr::render_element(rsx! {
            FixtureTabHarness { tab: AppTab::Tuition }
        });
        assert!(tuition_html.contains("5.400.000 đ"));

        let grades_html = dioxus_ssr::render_element(rsx! {
            FixtureTabHarness { tab: AppTab::Grades }
        });
        assert!(grades_html.contains("GPA Tích lũy"));
        assert!(grades_html.contains("Tiến độ CTĐT"));
        assert!(grades_html.contains("Mục tiêu GPA"));
        assert!(grades_html.contains("Cấu trúc dữ liệu và giải thuật"));
    }

    #[component]
    fn FixtureProgramHarness() -> Element {
        let state = AppState::init();
        state.load_test_fixture();
        use_context_provider(|| state);
        rsx! { components::grades_view::EducationProgramSection {} }
    }

    #[component]
    fn FixtureGoalHarness() -> Element {
        let state = AppState::init();
        state.load_test_fixture();
        use_context_provider(|| state);
        rsx! { components::grades_view::GpaImprovementSection {} }
    }

    #[test]
    fn renders_education_program_and_gpa_improvement_sections() {
        let prog_html = dioxus_ssr::render_element(rsx! { FixtureProgramHarness {} });
        assert!(prog_html.contains("Hoàn thành chương trình đào tạo"));
        assert!(prog_html.contains("Khối kiến thức giáo dục đại cương"));
        assert!(prog_html.contains("Đồ án tốt nghiệp"));

        let goal_html = dioxus_ssr::render_element(rsx! { FixtureGoalHarness {} });
        assert!(goal_html.contains("GPA dự kiến sau cải thiện"));
        assert!(goal_html.contains("Cải thiện lên A (4.0)"));
        assert!(goal_html.contains("Cải thiện lên B (3.0)"));
        assert!(!goal_html.contains("B+"));
        assert!(goal_html.contains("Giải tích 2"));
    }
}
