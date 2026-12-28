use std::collections::HashMap;

use crate::models::{
    EducationBlock, EducationProgramProgress, ProgramInfo, ProgramSubjectItem, StudentMark,
};

/// Check if a knowledge block is a non-GPA conditional block (GDQP, GDTC, Chuẩn đầu ra, etc.).
pub fn is_excluded_gpa_block_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("quốc phòng")
        || lower.contains("an ninh")
        || lower.contains("thể chất")
        || lower.contains("chuẩn đầu ra")
        || lower.contains("môn học điều kiện")
}

/// Check if a subject code/name is a non-GPA conditional subject (GDQP/GDTC/English output).
pub fn is_excluded_gpa_subject(code: &str, name: &str) -> bool {
    let upper = code.trim().to_uppercase();
    let lower = name.to_lowercase();
    upper.starts_with("GDQP")
        || upper.starts_with("GDTC")
        || upper.starts_with("PE")
        || lower.contains("quốc phòng")
        || lower.contains("an ninh")
        || lower.contains("thể chất")
        || lower.contains("chuẩn đầu ra")
}

/// Recursively compute curriculum completion metrics from TLU `EducationBlock` tree.
/// Optionally enriches subjects with best grades from `marks` if the program tree didn't include them.
pub fn summarize_education_program(
    program_info: ProgramInfo,
    mut blocks: Vec<EducationBlock>,
    marks: &[StudentMark],
) -> EducationProgramProgress {
    let mut best_marks: HashMap<String, &StudentMark> = HashMap::new();
    for m in marks {
        let code = m.subject_code.trim().to_uppercase();
        if code.is_empty() {
            continue;
        }
        best_marks
            .entry(code)
            .and_modify(|cur| {
                if m.mark.unwrap_or(-1.0) > cur.mark.unwrap_or(-1.0) {
                    *cur = m;
                }
            })
            .or_insert(m);
    }

    for block in &mut blocks {
        enrich_block(block, false, &best_marks);
    }

    let mut total_required_credits = 0u32;
    let mut total_passed_credits = 0u32;
    let mut remaining_gpa_credits = 0u32;
    let mut completed_subjects_count = 0usize;
    let mut incomplete_subjects_count = 0usize;

    for block in &blocks {
        let (req, pass, rem_gpa, done_cnt, todo_cnt) = aggregate_block(block);
        total_required_credits += req;
        total_passed_credits += pass;
        remaining_gpa_credits += rem_gpa;
        completed_subjects_count += done_cnt;
        incomplete_subjects_count += todo_cnt;
    }

    let remaining_credits = total_required_credits.saturating_sub(total_passed_credits);
    let completion_percent = if total_required_credits > 0 {
        ((total_passed_credits as f64 / total_required_credits as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    EducationProgramProgress {
        program_info,
        blocks,
        total_required_credits,
        total_passed_credits,
        remaining_credits,
        remaining_gpa_credits,
        completion_percent: (completion_percent * 10.0).round() / 10.0,
        completed_subjects_count,
        incomplete_subjects_count,
    }
}

fn enrich_block(
    block: &mut EducationBlock,
    parent_excluded: bool,
    best_marks: &HashMap<String, &StudentMark>,
) {
    let excluded = parent_excluded
        || block.is_excluded_from_gpa
        || is_excluded_gpa_block_name(&block.display_name);
    block.is_excluded_from_gpa = excluded;

    for subj in &mut block.subjects {
        let subj_excluded = excluded || is_excluded_gpa_subject(&subj.subject_code, &subj.subject_name);
        if subj_excluded {
            subj.is_counted_in_gpa = false;
        }
        let code_key = subj.subject_code.trim().to_uppercase();
        if let Some(m) = best_marks.get(&code_key) {
            if subj.char_mark.is_empty() && !m.char_mark.is_empty() {
                subj.char_mark = m.char_mark.clone();
            }
            if subj.mark_4.is_none() {
                subj.mark_4 = crate::gpa::mark_to_gpa4(m);
            }
            if !subj.has_mark && m.mark.is_some() {
                subj.has_mark = true;
            }
            if !subj.passed {
                if let Some(g4) = subj.mark_4 {
                    subj.passed = g4 >= 1.0;
                }
            }
            if !m.is_calculate_mark {
                subj.is_counted_in_gpa = false;
            }
        }
    }

    for child in &mut block.children {
        enrich_block(child, excluded, best_marks);
    }

    // Recompute missing totals from direct subjects or children if server omitted them.
    if block.total_credits == 0 {
        if block.min_credits > 0 {
            block.total_credits = block.min_credits;
        } else if !block.children.is_empty() {
            block.total_credits = block.children.iter().map(|c| c.total_credits).sum();
        } else {
            block.total_credits = block.subjects.iter().map(|s| s.credits as u32).sum();
        }
    }

    if block.passed_credits == 0 {
        if !block.children.is_empty() {
            block.passed_credits = block.children.iter().map(|c| c.passed_credits).sum();
        } else {
            block.passed_credits = block
                .subjects
                .iter()
                .filter(|s| s.passed)
                .map(|s| s.credits as u32)
                .sum();
        }
    }

    if block.total_credits > 0 && block.passed_credits >= block.total_credits {
        block.is_complete = true;
    }
}

fn aggregate_block(block: &EducationBlock) -> (u32, u32, u32, usize, usize) {
    if !block.children.is_empty() {
        let mut req = 0u32;
        let mut pass = 0u32;
        let mut rem_gpa = 0u32;
        let mut done_cnt = 0usize;
        let mut todo_cnt = 0usize;

        for child in &block.children {
            let (r, p, rg, dc, tc) = aggregate_block(child);
            req += r;
            pass += p;
            rem_gpa += rg;
            done_cnt += dc;
            todo_cnt += tc;
        }

        // If parent defines an explicit required cap (e.g. elective block min_credits), respect it.
        let effective_req = if block.total_credits > 0 {
            block.total_credits
        } else {
            req
        };
        let effective_pass = if block.passed_credits > 0 {
            block.passed_credits.min(effective_req)
        } else {
            pass.min(effective_req)
        };
        let effective_rem_gpa = if block.is_excluded_from_gpa {
            0
        } else if rem_gpa > 0 {
            rem_gpa.min(effective_req.saturating_sub(effective_pass))
        } else {
            effective_req.saturating_sub(effective_pass)
        };

        (
            effective_req,
            effective_pass,
            effective_rem_gpa,
            done_cnt,
            todo_cnt,
        )
    } else {
        let req = if block.total_credits > 0 {
            block.total_credits
        } else if block.min_credits > 0 {
            block.min_credits
        } else {
            block.subjects.iter().map(|s| s.credits as u32).sum()
        };

        let pass = block.passed_credits.min(req);
        let rem = req.saturating_sub(pass);
        let rem_gpa = if block.is_excluded_from_gpa { 0 } else { rem };

        let done_cnt = block.subjects.iter().filter(|s| s.passed).count();
        let todo_cnt = block.subjects.iter().filter(|s| !s.passed).count();

        (req, pass, rem_gpa, done_cnt, todo_cnt)
    }
}

/// Group flat `/programsubject/tree/{programId}/1/10000` subjects into knowledge blocks (fallback).
pub fn build_blocks_from_flat_subjects(
    subjects: Vec<(String, ProgramSubjectItem)>,
) -> Vec<EducationBlock> {
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, Vec<ProgramSubjectItem>> = HashMap::new();

    for (block_name, subj) in subjects {
        let key = if block_name.trim().is_empty() {
            "Khối kiến thức chung".to_string()
        } else {
            block_name
        };
        if !map.contains_key(&key) {
            order.push(key.clone());
        }
        map.entry(key).or_default().push(subj);
    }

    order
        .into_iter()
        .enumerate()
        .map(|(idx, name)| {
            let list = map.remove(&name).unwrap_or_default();
            let total: u32 = list.iter().map(|s| s.credits as u32).sum();
            let passed: u32 = list
                .iter()
                .filter(|s| s.passed)
                .map(|s| s.credits as u32)
                .sum();
            let excluded = is_excluded_gpa_block_name(&name);
            EducationBlock {
                id: (idx as i64) + 1,
                block_type: 1,
                display_name: name,
                passed_credits: passed,
                total_credits: total,
                min_credits: total,
                is_complete: total > 0 && passed >= total,
                is_excluded_from_gpa: excluded,
                subjects: list,
                children: Vec::new(),
            }
        })
        .collect()
}
