use crate::models::{day_of_week_label, EnrolledCourse, RegistrationClass, TimetableSlot};

/// Detailed description of a schedule conflict between a candidate registration class
/// and an already selected / enrolled class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleConflict {
    pub conflicting_subject: String,
    pub conflicting_class_code: String,
    pub day_of_week: u8,
    pub overlap_start_period: u8,
    pub overlap_end_period: u8,
    pub overlap_from_week: u8,
    pub overlap_to_week: u8,
}

impl ScheduleConflict {
    /// Human-readable Vietnamese warning shown directly on the registration card.
    pub fn describe(&self) -> String {
        let day = day_of_week_label(self.day_of_week);
        let periods = if self.overlap_start_period == self.overlap_end_period {
            format!("Tiết {}", self.overlap_start_period)
        } else {
            format!(
                "Tiết {}–{}",
                self.overlap_start_period, self.overlap_end_period
            )
        };
        let weeks = if self.overlap_from_week > 0 && self.overlap_to_week > 0 {
            format!(" (Tuần {}–{})", self.overlap_from_week, self.overlap_to_week)
        } else {
            String::new()
        };
        format!(
            "Trùng với {} ({}) • {}, {}{}",
            self.conflicting_subject, self.conflicting_class_code, day, periods, weeks
        )
    }
}

/// Check if two timetable slots overlap in day-of-week, weeks, and teaching periods.
pub fn slots_overlap(a: &TimetableSlot, b: &TimetableSlot) -> Option<(u8, u8, u8, u8)> {
    if a.day_of_week == 0 || b.day_of_week == 0 || a.day_of_week != b.day_of_week {
        return None;
    }

    // Period overlap
    let a_start_p = a.start_hour;
    let a_end_p = a.end_hour.max(a.start_hour);
    let b_start_p = b.start_hour;
    let b_end_p = b.end_hour.max(b.start_hour);

    if a_start_p == 0 || b_start_p == 0 {
        return None;
    }

    let p_start = a_start_p.max(b_start_p);
    let p_end = a_end_p.min(b_end_p);
    if p_start > p_end {
        return None;
    }

    // Week range overlap (0 means unspecified / all weeks)
    let a_from_w = if a.from_week == 0 { 1 } else { a.from_week };
    let a_to_w = if a.to_week == 0 { 52 } else { a.to_week };
    let b_from_w = if b.from_week == 0 { 1 } else { b.from_week };
    let b_to_w = if b.to_week == 0 { 52 } else { b.to_week };

    let w_start = a_from_w.max(b_from_w);
    let w_end = a_to_w.min(b_to_w);
    if w_start > w_end {
        return None;
    }

    Some((p_start, p_end, w_start, w_end))
}

/// Detect all schedule conflicts for `candidate` against currently selected registration
/// classes (excluding itself and other sections of the exact same subject when switching).
pub fn detect_conflicts_against_selected(
    candidate: &RegistrationClass,
    selected_classes: &[&RegistrationClass],
) -> Vec<ScheduleConflict> {
    let mut conflicts = Vec::new();

    for existing in selected_classes {
        // Don't flag conflict against itself or another section of the same subject.
        if existing.id == candidate.id {
            continue;
        }
        if candidate.subject_id != 0 && existing.subject_id == candidate.subject_id {
            continue;
        }
        if !candidate.subject_name.is_empty() && existing.subject_name == candidate.subject_name {
            continue;
        }

        for cand_slot in &candidate.timetables {
            for ex_slot in &existing.timetables {
                if let Some((p_start, p_end, w_start, w_end)) = slots_overlap(cand_slot, ex_slot) {
                    let class_code = if !existing.display_code.is_empty() {
                        existing.display_code.clone()
                    } else {
                        existing.code.clone()
                    };
                    conflicts.push(ScheduleConflict {
                        conflicting_subject: existing.subject_name.clone(),
                        conflicting_class_code: class_code,
                        day_of_week: cand_slot.day_of_week,
                        overlap_start_period: p_start,
                        overlap_end_period: p_end,
                        overlap_from_week: w_start,
                        overlap_to_week: w_end,
                    });
                }
            }
        }
    }

    conflicts
}

/// Also detect conflicts against already-enrolled courses in the same semester.
pub fn detect_conflicts_against_enrolled(
    candidate: &RegistrationClass,
    enrolled_courses: &[EnrolledCourse],
) -> Vec<ScheduleConflict> {
    let mut conflicts = Vec::new();

    for existing in enrolled_courses {
        if !candidate.subject_name.is_empty() && existing.subject_name == candidate.subject_name {
            continue;
        }
        for cand_slot in &candidate.timetables {
            for ex_slot in &existing.timetables {
                if let Some((p_start, p_end, w_start, w_end)) = slots_overlap(cand_slot, ex_slot) {
                    conflicts.push(ScheduleConflict {
                        conflicting_subject: existing.subject_name.clone(),
                        conflicting_class_code: existing.class_code.clone(),
                        day_of_week: cand_slot.day_of_week,
                        overlap_start_period: p_start,
                        overlap_end_period: p_end,
                        overlap_from_week: w_start,
                        overlap_to_week: w_end,
                    });
                }
            }
        }
    }

    conflicts
}
