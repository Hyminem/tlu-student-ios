use dioxus::prelude::*;
use tlu_core::{day_of_week_short, session_phase, ScheduleSession};

/// Origin of a block rendered in the weekly timetable grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridKind {
    /// Class from the official enrolled timetable.
    Enrolled,
    /// Class already registered successfully in the current registration period.
    Registered,
    /// Class pinned in the registration tab (not registered yet).
    Pinned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridEntry {
    pub session: ScheduleSession,
    pub kind: GridKind,
}

fn weeks_overlap(a: &ScheduleSession, b: &ScheduleSession) -> bool {
    let norm = |s: &ScheduleSession| {
        let from = if s.from_week == 0 { 1 } else { s.from_week };
        let to = if s.to_week == 0 { 52 } else { s.to_week };
        (from, to)
    };
    let (af, at) = norm(a);
    let (bf, bt) = norm(b);
    af <= bt && bf <= at
}

/// Whether `entry` overlaps in time with any other class in `all`.
pub fn entry_has_conflict(entry: &GridEntry, all: &[GridEntry]) -> bool {
    let s = &entry.session;
    all.iter().any(|o| {
        let t = &o.session;
        t.course_id != s.course_id
            && t.day_of_week == s.day_of_week
            && t.start_period <= s.end_period
            && s.start_period <= t.end_period
            && weeks_overlap(s, t)
    })
}

/// Weekly timetable grid (Mon..Sun × periods 1..15) shared by the schedule tab and
/// the registration tab ("TKB tuần dự kiến" with pinned classes).
#[component]
pub fn WeekGrid(
    entries: Vec<GridEntry>,
    highlight_day: Option<u8>,
    /// Last week of giai đoạn 1 (0 = không chia giai đoạn).
    split_week: u8,
    on_select: EventHandler<GridEntry>,
) -> Element {
    rsx! {
        div { class: "grid-scroll",
            div { class: "timetable-grid",
                div { class: "grid-head", "T" }
                for day in 2u8..=7u8 {
                    div {
                        key: "head-{day}",
                        class: if highlight_day == Some(day) { "grid-head today" } else { "grid-head" },
                        "{day_of_week_short(day)}"
                    }
                }

                for period in 1u8..=15u8 {
                    div { key: "p-{period}", class: "grid-period", "{period}" }
                    for day in 2u8..=7u8 {
                        {
                            let starting: Vec<GridEntry> = entries
                                .iter()
                                .filter(|e| e.session.day_of_week == day && e.session.start_period == period)
                                .cloned()
                                .collect();
                            rsx! {
                                div { key: "c-{period}-{day}", class: "grid-cell grid-cell-stack",
                                    for entry in starting {
                                        {
                                            let conflict = entry_has_conflict(&entry, &entries);
                                            let span = entry.session.period_span() as i32;
                                            let height_px = span * 46 - 4;
                                            // Tô màu theo giai đoạn (GĐ1 / GĐ2 / cả kỳ) thay vì mỗi môn một màu cho đỡ rối mắt
                                            let phase = session_phase(&entry.session, split_week);
                                            let mut cls = format!("grid-block {}", phase.css_class());
                                            if entry.kind == GridKind::Pinned {
                                                cls.push_str(" pinned");
                                            }
                                            if conflict {
                                                cls.push_str(" conflict");
                                            }
                                            let tag = match (entry.kind, conflict) {
                                                (_, true) => Some("Trùng"),
                                                (GridKind::Pinned, false) => Some("Ghim"),
                                                (GridKind::Registered, false) => Some("Đã ĐK"),
                                                (GridKind::Enrolled, false) => None,
                                            };
                                            let name = entry.session.subject_name.clone();
                                            let room = entry.session.room.clone();
                                            let show_room = !room.is_empty() && !(tag.is_some() && room == "Chưa xếp");
                                            let key = format!(
                                                "{}-{:?}-{}-{}",
                                                entry.session.course_id,
                                                entry.kind,
                                                entry.session.from_week,
                                                entry.session.start_period
                                            );
                                            let selected = entry.clone();
                                            rsx! {
                                                div {
                                                    key: "{key}",
                                                    class: "{cls}",
                                                    style: "position: relative; z-index: 2; height: {height_px}px; cursor: pointer;",
                                                    onclick: move |_| on_select.call(selected.clone()),
                                                    div { style: "overflow: hidden; text-overflow: ellipsis;",
                                                        "{name}"
                                                    }
                                                    div { style: "opacity: 0.9; font-size: 9.5px; display: flex; flex-wrap: wrap; align-items: center; gap: 3px; line-height: 1.15;",
                                                        if let Some(t) = tag {
                                                            span { class: "grid-tag", style: "margin-right: 0;", "{t}" }
                                                        }
                                                        if show_room {
                                                            span { style: "overflow: hidden; text-overflow: ellipsis; white-space: nowrap;", "{room}" }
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
            }
        }
    }
}
