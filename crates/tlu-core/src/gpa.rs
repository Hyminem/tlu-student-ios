use std::collections::HashMap;

use crate::models::StudentMark;

/// Convert a TLU letter grade (strictly A, B, C, D, F) to the 4.0 scale (4, 3, 2, 1, 0).
pub fn letter_to_gpa4(char_mark: &str) -> Option<f64> {
    match char_mark.trim().to_uppercase().as_str() {
        "A" => Some(4.0),
        "B" => Some(3.0),
        "C" => Some(2.0),
        "D" => Some(1.0),
        "F" => Some(0.0),
        _ => None,
    }
}

/// Convert a 10-point score to TLU 5-tier letter grade (A/B/C/D/F) and 4/3/2/1/0 scale
/// when `charMark` is missing.
pub fn score10_to_letter_and_gpa4(score: f64) -> (&'static str, f64) {
    if score >= 8.5 {
        ("A", 4.0)
    } else if score >= 7.0 {
        ("B", 3.0)
    } else if score >= 5.5 {
        ("C", 2.0)
    } else if score >= 4.0 {
        ("D", 1.0)
    } else {
        ("F", 0.0)
    }
}

/// Convert a 4.0 scale value back into its TLU letter label (A/B/C/D/F).
pub fn gpa4_to_letter(gpa4: f64) -> &'static str {
    if gpa4 >= 3.5 {
        "A"
    } else if gpa4 >= 2.5 {
        "B"
    } else if gpa4 >= 1.5 {
        "C"
    } else if gpa4 >= 0.5 {
        "D"
    } else {
        "F"
    }
}

/// Resolve the 4.0 GPA value (4, 3, 2, 1, or 0) for a single `StudentMark`.
pub fn mark_to_gpa4(mark: &StudentMark) -> Option<f64> {
    if let Some(g) = letter_to_gpa4(&mark.char_mark) {
        return Some(g);
    }
    mark.mark.map(|s| score10_to_letter_and_gpa4(s).1)
}

/// Academic classification based on TLU 4.0 GPA scale.
pub fn academic_standing(gpa4: f64) -> &'static str {
    if gpa4 >= 3.6 {
        "Xuất sắc"
    } else if gpa4 >= 3.2 {
        "Giỏi"
    } else if gpa4 >= 2.5 {
        "Khá"
    } else if gpa4 >= 2.0 {
        "Trung bình"
    } else if gpa4 >= 1.0 {
        "Yếu"
    } else {
        "Kém"
    }
}

/// Per-semester GPA breakdown.
#[derive(Debug, Clone, PartialEq)]
pub struct SemesterGpa {
    pub semester_id: i64,
    pub semester_code: String,
    pub semester_name: String,
    pub gpa_4: f64,
    pub gpa_10: f64,
    pub counted_credits: u32,
    pub passed_credits: u32,
    pub subject_count: usize,
}

/// Cumulative GPA and credit summary across all grades.
#[derive(Debug, Clone, PartialEq)]
pub struct GpaSummary {
    pub gpa_4: f64,
    pub gpa_10: f64,
    pub total_passed_credits: u32,
    pub total_counted_credits: u32,
    pub failed_subjects: usize,
    pub standing: &'static str,
    /// Counts for TLU 5-tier grades: `[A, B, C, D, F]`.
    pub grade_counts: [usize; 5],
    pub by_semester: Vec<SemesterGpa>,
}

/// Deduplicate retaken/improved subjects by keeping the best passing attempt
/// (or latest attempt if all attempts failed) so cumulative GPA and earned credits
/// do not double-count the same subject.
pub fn deduplicate_best_marks(marks: &[StudentMark]) -> Vec<StudentMark> {
    let mut grouped: HashMap<String, Vec<&StudentMark>> = HashMap::new();
    let mut uncoded: Vec<StudentMark> = Vec::new();

    for m in marks {
        if m.subject_code.trim().is_empty() {
            uncoded.push(m.clone());
        } else {
            grouped
                .entry(m.subject_code.trim().to_uppercase())
                .or_default()
                .push(m);
        }
    }

    let mut best: Vec<StudentMark> = Vec::with_capacity(grouped.len() + uncoded.len());
    for (_, attempts) in grouped {
        let winner = attempts
            .into_iter()
            .max_by(|a, b| {
                let score_a = mark_to_gpa4(a).unwrap_or(-1.0);
                let score_b = mark_to_gpa4(b).unwrap_or(-1.0);
                score_a
                    .total_cmp(&score_b)
                    .then_with(|| a.mark.unwrap_or(-1.0).total_cmp(&b.mark.unwrap_or(-1.0)))
                    .then_with(|| a.semester_id.cmp(&b.semester_id))
                    .then_with(|| a.study_time.cmp(&b.study_time))
            })
            .expect("group is non-empty");
        best.push(winner.clone());
    }

    best.extend(uncoded);
    best
}

fn grade_bucket_index(letter: &str) -> Option<usize> {
    match letter.trim().to_uppercase().as_str() {
        "A" => Some(0),
        "B" => Some(1),
        "C" => Some(2),
        "D" => Some(3),
        "F" => Some(4),
        _ => None,
    }
}

/// Calculate cumulative and per-semester GPA summaries from raw TLU student marks.
pub fn calculate_gpa(marks: &[StudentMark]) -> GpaSummary {
    let deduped = deduplicate_best_marks(marks);

    let mut sum_gpa4 = 0.0;
    let mut sum_gpa10 = 0.0;
    let mut counted_credits: u32 = 0;
    let mut passed_credits: u32 = 0;
    let mut failed_subjects: usize = 0;
    let mut grade_counts = [0usize; 5];

    for m in &deduped {
        let Some(g4) = mark_to_gpa4(m) else {
            continue;
        };
        let letter = if !m.char_mark.trim().is_empty() {
            m.char_mark.as_str()
        } else if let Some(s) = m.mark {
            score10_to_letter_and_gpa4(s).0
        } else {
            ""
        };
        if let Some(idx) = grade_bucket_index(letter) {
            grade_counts[idx] += 1;
        }

        let is_pass = g4 >= 1.0;
        if is_pass {
            passed_credits += m.credits as u32;
        } else {
            failed_subjects += 1;
        }

        if m.is_calculate_mark && m.credits > 0 {
            let cr = m.credits as f64;
            sum_gpa4 += g4 * cr;
            sum_gpa10 += m.mark.unwrap_or(0.0) * cr;
            counted_credits += m.credits as u32;
        }
    }

    let gpa_4 = if counted_credits > 0 {
        (sum_gpa4 / counted_credits as f64 * 100.0).round() / 100.0
    } else {
        0.0
    };
    let gpa_10 = if counted_credits > 0 {
        (sum_gpa10 / counted_credits as f64 * 100.0).round() / 100.0
    } else {
        0.0
    };

    // Per-semester GPA (uses raw marks inside each semester)
    let mut sem_map: HashMap<i64, Vec<&StudentMark>> = HashMap::new();
    for m in marks {
        sem_map.entry(m.semester_id).or_default().push(m);
    }

    let mut by_semester: Vec<SemesterGpa> = sem_map
        .into_iter()
        .map(|(sem_id, list)| {
            let mut s4 = 0.0;
            let mut s10 = 0.0;
            let mut s_counted = 0u32;
            let mut s_passed = 0u32;
            let first = list[0];
            for m in &list {
                if let Some(g4) = mark_to_gpa4(m) {
                    if g4 >= 1.0 {
                        s_passed += m.credits as u32;
                    }
                    if m.is_calculate_mark && m.credits > 0 {
                        s4 += g4 * m.credits as f64;
                        s10 += m.mark.unwrap_or(0.0) * m.credits as f64;
                        s_counted += m.credits as u32;
                    }
                }
            }
            SemesterGpa {
                semester_id: sem_id,
                semester_code: first.semester_code.clone(),
                semester_name: if first.semester_name.is_empty() {
                    format!("Học kỳ #{sem_id}")
                } else {
                    first.semester_name.clone()
                },
                gpa_4: if s_counted > 0 {
                    (s4 / s_counted as f64 * 100.0).round() / 100.0
                } else {
                    0.0
                },
                gpa_10: if s_counted > 0 {
                    (s10 / s_counted as f64 * 100.0).round() / 100.0
                } else {
                    0.0
                },
                counted_credits: s_counted,
                passed_credits: s_passed,
                subject_count: list.len(),
            }
        })
        .collect();

    by_semester.sort_by(|a, b| b.semester_id.cmp(&a.semester_id));

    GpaSummary {
        gpa_4,
        gpa_10,
        total_passed_credits: passed_credits,
        total_counted_credits: counted_credits,
        failed_subjects,
        standing: academic_standing(gpa_4),
        grade_counts,
        by_semester,
    }
}

/// A single completed GPA-counted course that can be retaken/improved up to B (3) or A (4).
#[derive(Debug, Clone, PartialEq)]
pub struct RetakeCandidate {
    pub subject_code: String,
    pub subject_name: String,
    pub credits: u8,
    pub current_letter: String,
    pub current_gpa4: f64,
    pub current_mark10: Option<f64>,
    pub semester_name: String,
    /// GPA gain if improved to B (3.0), when `current_gpa4 < 3.0` (F, D, C).
    pub gain_to_b: Option<f64>,
    /// GPA gain if improved to A (4.0), when `current_gpa4 < 4.0` (F, D, C, B).
    pub gain_to_a: Option<f64>,
}

/// One suggested retake step inside an auto-generated improvement plan.
#[derive(Debug, Clone, PartialEq)]
pub struct RetakePlanItem {
    pub subject_code: String,
    pub subject_name: String,
    pub credits: u8,
    pub from_letter: String,
    pub from_gpa4: f64,
    pub to_letter: String,
    pub to_gpa4: f64,
    pub gpa_gain: f64,
}

/// Auto-generated minimal retake plan targeting a specific upgrade ceiling (B = 3 or A = 4).
#[derive(Debug, Clone, PartialEq)]
pub struct RetakePlan {
    pub target_grade_label: String,
    pub target_grade_4: f64,
    pub items: Vec<RetakePlanItem>,
    pub total_retake_credits: u32,
    pub resulting_gpa: f64,
    pub reaches_target: bool,
}

/// Full GPA goal analysis combining current grades, optional remaining curriculum credits,
/// ranked improvable courses, and optimal retake plans (B = 3.0 and A = 4.0).
#[derive(Debug, Clone, PartialEq)]
pub struct GpaImprovementAnalysis {
    pub target_gpa: f64,
    pub current_gpa: f64,
    pub current_counted_credits: u32,
    pub remaining_gpa_credits: u32,
    pub future_expected_gpa4: f64,
    /// Projected GPA with remaining credits at `future_expected_gpa4` and NO retakes.
    pub baseline_projected_gpa: f64,
    /// Average 4.0 GPA needed on remaining credits alone to hit `target_gpa` without retakes.
    pub required_avg_on_remaining: Option<f64>,
    /// Maximum possible GPA if every improvable course becomes A (4.0) and remaining credits get A.
    pub max_possible_gpa: f64,
    pub already_meets_target: bool,
    pub candidates: Vec<RetakeCandidate>,
    pub plan_to_b: RetakePlan,
    pub plan_to_a: RetakePlan,
}

/// Result of simulating user-chosen per-subject target upgrades (`subject_code -> 3.0 or 4.0`).
#[derive(Debug, Clone, PartialEq)]
pub struct CustomSimulationResult {
    pub simulated_gpa: f64,
    pub delta_from_baseline: f64,
    pub retake_subjects_count: usize,
    pub retake_credits: u32,
    pub reaches_target: bool,
    pub shortfall_gpa: f64,
    pub standing: &'static str,
}

/// Analyze how to reach `target_gpa` by improving existing subjects to B (3.0) or A (4.0)
/// under TLU's ABCDF (4-3-2-1-0) grading scale, optionally accounting for `remaining_gpa_credits`.
pub fn analyze_gpa_improvement(
    marks: &[StudentMark],
    target_gpa: f64,
    remaining_gpa_credits: u32,
    future_expected_gpa4: f64,
) -> GpaImprovementAnalysis {
    let target_gpa = target_gpa.clamp(0.0, 4.0);
    let future_expected_gpa4 = future_expected_gpa4.clamp(0.0, 4.0);
    let deduped = deduplicate_best_marks(marks);

    let mut current_points = 0.0;
    let mut current_credits = 0u32;
    let mut improvable_raw: Vec<(&StudentMark, f64, String)> = Vec::new();

    for m in &deduped {
        if !m.is_calculate_mark || m.credits == 0 {
            continue;
        }
        let Some(g4) = mark_to_gpa4(m) else {
            continue;
        };
        current_points += g4 * m.credits as f64;
        current_credits += m.credits as u32;

        if g4 < 4.0 {
            let letter = if !m.char_mark.trim().is_empty() {
                m.char_mark.trim().to_uppercase()
            } else {
                gpa4_to_letter(g4).to_string()
            };
            improvable_raw.push((m, g4, letter));
        }
    }

    let current_gpa = if current_credits > 0 {
        (current_points / current_credits as f64 * 100.0).round() / 100.0
    } else {
        0.0
    };

    let total_denom = (current_credits + remaining_gpa_credits) as f64;
    let baseline_points = current_points + (remaining_gpa_credits as f64 * future_expected_gpa4);
    let baseline_projected_gpa = if total_denom > 0.0 {
        (baseline_points / total_denom * 100.0).round() / 100.0
    } else {
        0.0
    };

    let required_avg_on_remaining = if remaining_gpa_credits > 0 {
        let needed_points = target_gpa * total_denom - current_points;
        Some((needed_points / remaining_gpa_credits as f64 * 100.0).round() / 100.0)
    } else {
        None
    };

    let max_retake_points: f64 = improvable_raw
        .iter()
        .map(|(m, g4, _)| (4.0 - g4) * m.credits as f64)
        .sum();
    let max_possible_gpa = if total_denom > 0.0 {
        let max_pts = current_points + max_retake_points + (remaining_gpa_credits as f64 * 4.0);
        ((max_pts / total_denom) * 100.0).round() / 100.0
    } else {
        0.0
    };

    let mut candidates: Vec<RetakeCandidate> = improvable_raw
        .into_iter()
        .map(|(m, g4, letter)| {
            let cr = m.credits as f64;
            let calc_gain = |ceil: f64| -> Option<f64> {
                if g4 < ceil && total_denom > 0.0 {
                    Some(((ceil - g4) * cr / total_denom * 1000.0).round() / 1000.0)
                } else {
                    None
                }
            };
            RetakeCandidate {
                subject_code: m.subject_code.clone(),
                subject_name: m.subject_name.clone(),
                credits: m.credits,
                current_letter: letter,
                current_gpa4: g4,
                current_mark10: m.mark,
                semester_name: m.semester_name.clone(),
                gain_to_b: calc_gain(3.0),
                gain_to_a: calc_gain(4.0),
            }
        })
        .collect();

    // Rank best ROI courses first: highest GPA gain to A, then lowest current grade, then higher credits.
    candidates.sort_by(|a, b| {
        b.gain_to_a
            .unwrap_or(0.0)
            .total_cmp(&a.gain_to_a.unwrap_or(0.0))
            .then_with(|| a.current_gpa4.total_cmp(&b.current_gpa4))
            .then_with(|| b.credits.cmp(&a.credits))
    });

    let build_plan = |label: &str, ceil: f64| -> RetakePlan {
        if total_denom <= 0.0 || baseline_projected_gpa + 1e-9 >= target_gpa {
            return RetakePlan {
                target_grade_label: label.to_string(),
                target_grade_4: ceil,
                items: Vec::new(),
                total_retake_credits: 0,
                resulting_gpa: baseline_projected_gpa,
                reaches_target: baseline_projected_gpa + 1e-9 >= target_gpa,
            };
        }

        let mut eligible: Vec<&RetakeCandidate> = candidates
            .iter()
            .filter(|c| c.current_gpa4 < ceil)
            .collect();
        eligible.sort_by(|a, b| {
            let pa = (ceil - a.current_gpa4) * a.credits as f64;
            let pb = (ceil - b.current_gpa4) * b.credits as f64;
            pb.total_cmp(&pa)
                .then_with(|| a.current_gpa4.total_cmp(&b.current_gpa4))
                .then_with(|| a.credits.cmp(&b.credits))
        });

        let mut acc_points = baseline_points;
        let mut items = Vec::new();
        let mut retake_credits = 0u32;

        for c in eligible {
            if acc_points / total_denom + 1e-9 >= target_gpa {
                break;
            }
            let delta_pts = (ceil - c.current_gpa4) * c.credits as f64;
            acc_points += delta_pts;
            retake_credits += c.credits as u32;
            items.push(RetakePlanItem {
                subject_code: c.subject_code.clone(),
                subject_name: c.subject_name.clone(),
                credits: c.credits,
                from_letter: c.current_letter.clone(),
                from_gpa4: c.current_gpa4,
                to_letter: label.to_string(),
                to_gpa4: ceil,
                gpa_gain: (delta_pts / total_denom * 1000.0).round() / 1000.0,
            });
        }

        let resulting_gpa = ((acc_points / total_denom) * 100.0).round() / 100.0;
        RetakePlan {
            target_grade_label: label.to_string(),
            target_grade_4: ceil,
            items,
            total_retake_credits: retake_credits,
            resulting_gpa,
            reaches_target: (acc_points / total_denom) + 1e-9 >= target_gpa,
        }
    };

    let plan_to_b = build_plan("B", 3.0);
    let plan_to_a = build_plan("A", 4.0);

    GpaImprovementAnalysis {
        target_gpa,
        current_gpa,
        current_counted_credits: current_credits,
        remaining_gpa_credits,
        future_expected_gpa4,
        baseline_projected_gpa,
        required_avg_on_remaining,
        max_possible_gpa,
        already_meets_target: baseline_projected_gpa + 1e-9 >= target_gpa,
        candidates,
        plan_to_b,
        plan_to_a,
    }
}

/// Simulate exact GPA when user picks custom target grades (`B = 3.0` or `A = 4.0`) for specific subjects.
pub fn simulate_gpa_with_overrides(
    marks: &[StudentMark],
    target_gpa: f64,
    remaining_gpa_credits: u32,
    future_expected_gpa4: f64,
    overrides: &HashMap<String, f64>,
) -> CustomSimulationResult {
    let deduped = deduplicate_best_marks(marks);
    let mut base_points = 0.0;
    let mut sim_points = 0.0;
    let mut current_credits = 0u32;
    let mut retake_credits = 0u32;
    let mut retake_subjects_count = 0usize;

    for m in &deduped {
        if !m.is_calculate_mark || m.credits == 0 {
            continue;
        }
        let Some(g4) = mark_to_gpa4(m) else {
            continue;
        };
        let cr = m.credits as f64;
        base_points += g4 * cr;
        current_credits += m.credits as u32;

        let key = m.subject_code.trim().to_uppercase();
        if let Some(&new_g4) = overrides.get(&key) {
            if new_g4 > g4 {
                sim_points += new_g4.clamp(0.0, 4.0) * cr;
                retake_credits += m.credits as u32;
                retake_subjects_count += 1;
                continue;
            }
        }
        sim_points += g4 * cr;
    }

    let total_denom = (current_credits + remaining_gpa_credits) as f64;
    let future_pts = remaining_gpa_credits as f64 * future_expected_gpa4.clamp(0.0, 4.0);
    let base_gpa = if total_denom > 0.0 {
        (base_points + future_pts) / total_denom
    } else {
        0.0
    };
    let sim_gpa_raw = if total_denom > 0.0 {
        (sim_points + future_pts) / total_denom
    } else {
        0.0
    };

    let simulated_gpa = (sim_gpa_raw * 100.0).round() / 100.0;
    let delta_from_baseline = ((sim_gpa_raw - base_gpa) * 1000.0).round() / 1000.0;
    let reaches_target = sim_gpa_raw + 1e-9 >= target_gpa;
    let shortfall_gpa = if reaches_target {
        0.0
    } else {
        ((target_gpa - sim_gpa_raw) * 100.0).round() / 100.0
    };

    CustomSimulationResult {
        simulated_gpa,
        delta_from_baseline,
        retake_subjects_count,
        retake_credits,
        reaches_target,
        shortfall_gpa,
        standing: academic_standing(simulated_gpa),
    }
}
