use dioxus::prelude::*;

use crate::components::icons::{
    IconCalendar, IconExam, IconGrades, IconRegister, IconWallet,
};
use crate::state::{AppState, AppTab};

#[component]
pub fn TabBar() -> Element {
    let mut state = use_context::<AppState>();
    let active = *state.active_tab.read();

    let mut switch_to = move |tab: AppTab| {
        state.active_tab.set(tab);
        spawn(async move {
            state.ensure_tab_loaded(tab).await;
        });
    };

    rsx! {
        div { class: "gm-nav-wrap",
            nav { class: "gm-tab-bar",
                button {
                    class: if active == AppTab::Schedule { "tab-btn active" } else { "tab-btn" },
                    onclick: move |_| switch_to(AppTab::Schedule),
                    span { class: "tab-pill-icon", IconCalendar { size: 20 } }
                    span { "Lịch học" }
                }
                button {
                    class: if active == AppTab::Exams { "tab-btn active" } else { "tab-btn" },
                    onclick: move |_| switch_to(AppTab::Exams),
                    span { class: "tab-pill-icon", IconExam { size: 20 } }
                    span { "Lịch thi" }
                }
                button {
                    class: if active == AppTab::Registration { "tab-btn active" } else { "tab-btn" },
                    onclick: move |_| switch_to(AppTab::Registration),
                    span { class: "tab-pill-icon", IconRegister { size: 20 } }
                    span { "Đăng ký" }
                }
                button {
                    class: if active == AppTab::Tuition { "tab-btn active" } else { "tab-btn" },
                    onclick: move |_| switch_to(AppTab::Tuition),
                    span { class: "tab-pill-icon", IconWallet { size: 20 } }
                    span { "Học phí" }
                }
                button {
                    class: if active == AppTab::Grades { "tab-btn active" } else { "tab-btn" },
                    onclick: move |_| switch_to(AppTab::Grades),
                    span { class: "tab-pill-icon", IconGrades { size: 20 } }
                    span { "Học tập" }
                }
            }
        }
    }
}
