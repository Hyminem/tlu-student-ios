use dioxus::prelude::*;

use crate::state::{AppState, AppTab};

#[component]
pub fn TabBar() -> Element {
    let mut state = use_context::<AppState>();
    let active = *state.active_tab.read();

    let tabs = [
        (AppTab::Schedule, "📅", "Lịch học"),
        (AppTab::Exams, "📝", "Lịch thi"),
        (AppTab::Registration, "➕", "Đăng ký"),
        (AppTab::Tuition, "💳", "Học phí"),
        (AppTab::Grades, "🎓", "Điểm GPA"),
    ];

    rsx! {
        nav { class: "ios-tab-bar",
            for (tab, icon, label) in tabs {
                button {
                    key: "{label}",
                    class: if active == tab { "tab-btn active" } else { "tab-btn" },
                    onclick: move |_| state.active_tab.set(tab),
                    span { class: "tab-icon", "{icon}" }
                    span { "{label}" }
                }
            }
        }
    }
}
