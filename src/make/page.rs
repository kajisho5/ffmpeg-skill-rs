//! The review page.

use super::checks::Condition;
use super::edit::Edit;
use super::facts::Heard;
use super::plan::Plan;
use super::source::Source;
use ffskill::see::Seen;

pub struct Facts<'a> {
    pub src: &'a Source,
    pub h: &'a Heard,
    pub seen: &'a Seen,
    pub e: &'a Edit,
    pub plan: &'a Plan,
}

pub fn write(_: &Facts, _: &str, _: &[Condition], _: &str) {}
