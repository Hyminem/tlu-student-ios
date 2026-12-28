use dioxus::prelude::*;

mod components;
mod state;

use components::{
    exam_view::ExamView, grades_view::GradesView, login_view::LoginView,
    registration_view::RegistrationView, schedule_view::ScheduleView, tab_bar::TabBar,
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

    // Auto-load portal data when a saved session is restored at startup
    use_effect(move || {
        if *state.is_authenticated.read()
            && !*state.is_demo_mode.read()
            && state.semesters.read().is_empty()
        {
            spawn(async move {
                state.refresh_all().await;
            });
        }
    });

    let is_auth = *state.is_authenticated.read();

    rsx! {
        style { "{STYLESHEET}" }
        if !is_auth {
            LoginView {}
        } else {
            AuthenticatedShell {}
        }
    }
}

#[component]
fn AuthenticatedShell() -> Element {
    let mut state = use_context::<AppState>();
    let active_tab = *state.active_tab.read();
    let user = state.user.read().clone();
    let loading = *state.loading.read();
    let err = state.error_banner.read().clone();
    let toast = state.toast_message.read().clone();

    let title = match active_tab {
        AppTab::Schedule => "Lịch học",
        AppTab::Exams => "Lịch thi",
        AppTab::Registration => "Đăng ký môn",
        AppTab::Tuition => "Học phí",
        AppTab::Grades => "Điểm & GPA",
    };

    let subtitle = user
        .as_ref()
        .map(|u| format!("{} • {}", u.full_name, u.student_code))
        .unwrap_or_else(|| "Đại học Thủy Lợi".to_string());

    rsx! {
        div { class: "app-shell",
            header { class: "ios-header",
                div {
                    h1 { class: "ios-header-title", "{title}" }
                    div { class: "ios-header-sub", "{subtitle}" }
                }
                div { class: "header-actions",
                    button {
                        class: "icon-btn",
                        disabled: loading,
                        onclick: move |_| {
                            spawn(async move {
                                state.refresh_all().await;
                            });
                        },
                        if loading { "⏳" } else { "↻ Tải lại" }
                    }
                    button {
                        class: "icon-btn",
                        onclick: move |_| state.logout(),
                        "Thoát"
                    }
                }
            }

            main { class: "app-content",
                if let Some(msg) = err {
                    div { class: "banner banner-error row",
                        span { "{msg}" }
                        button {
                            style: "border: none; background: transparent; color: inherit; font-weight: 700; cursor: pointer;",
                            onclick: move |_| state.error_banner.set(None),
                            "✕"
                        }
                    }
                }
                if let Some(msg) = toast {
                    div { class: "banner banner-success row",
                        span { "{msg}" }
                        button {
                            style: "border: none; background: transparent; color: inherit; font-weight: 700; cursor: pointer;",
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
    }

    #[component]
    fn DemoTabHarness(tab: AppTab) -> Element {
        let mut state = AppState::init();
        state.load_demo();
        state.active_tab.set(tab);
        use_context_provider(|| state);
        rsx! { AuthenticatedShell {} }
    }

    #[test]
    fn renders_all_five_tabs_in_demo_mode() {
        let schedule_html = dioxus_ssr::render_element(rsx! {
            DemoTabHarness { tab: AppTab::Schedule }
        });
        assert!(schedule_html.contains("Lịch học"));
        assert!(schedule_html.contains("Lưới tuần"));

        let exam_html = dioxus_ssr::render_element(rsx! {
            DemoTabHarness { tab: AppTab::Exams }
        });
        assert!(exam_html.contains("Lịch thi"));
        assert!(exam_html.contains("SBD: 042"));

        let reg_html = dioxus_ssr::render_element(rsx! {
            DemoTabHarness { tab: AppTab::Registration }
        });
        assert!(reg_html.contains("Đăng ký học phần"));
        assert!(reg_html.contains("Trùng với Lập trình hệ thống với Rust"));

        let tuition_html = dioxus_ssr::render_element(rsx! {
            DemoTabHarness { tab: AppTab::Tuition }
        });
        assert!(tuition_html.contains("5.400.000 đ"));

        let grades_html = dioxus_ssr::render_element(rsx! {
            DemoTabHarness { tab: AppTab::Grades }
        });
        assert!(grades_html.contains("GPA Tích lũy"));
        assert!(grades_html.contains("Tiến độ CTĐT"));
        assert!(grades_html.contains("Cải thiện GPA"));
        assert!(grades_html.contains("Cấu trúc dữ liệu và giải thuật"));
    }

    #[component]
    fn DemoProgramHarness() -> Element {
        let state = AppState::init();
        state.load_demo();
        use_context_provider(|| state);
        rsx! { components::grades_view::EducationProgramSection {} }
    }

    #[component]
    fn DemoGoalHarness() -> Element {
        let state = AppState::init();
        state.load_demo();
        use_context_provider(|| state);
        rsx! { components::grades_view::GpaImprovementSection {} }
    }

    #[test]
    fn renders_education_program_and_gpa_improvement_sections() {
        let prog_html = dioxus_ssr::render_element(rsx! { DemoProgramHarness {} });
        assert!(prog_html.contains("Hoàn thành chương trình đào tạo"));
        assert!(prog_html.contains("Khối kiến thức giáo dục đại cương"));
        assert!(prog_html.contains("Đồ án tốt nghiệp"));

        let goal_html = dioxus_ssr::render_element(rsx! { DemoGoalHarness {} });
        assert!(goal_html.contains("GPA dự kiến sau cải thiện"));
        assert!(goal_html.contains("Cải thiện lên A (4.0)"));
        assert!(goal_html.contains("Cải thiện lên B (3.0)"));
        assert!(!goal_html.contains("B+"));
        assert!(goal_html.contains("Giải tích 2"));
    }
}
